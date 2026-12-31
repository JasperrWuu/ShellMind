import { ref } from "vue";
import type { Session } from "./terminal";

export const MAX_DEPLOY_TARGETS = 8;
const STEP_MS = 5_000;
const BATCH_MS = 60_000;
const POLL_MS = 150;

export type DeploymentItem = { tab: Session; attempt: number; text: string };
export type DeploymentResult = {
  id: number;
  attempt: number;
  label: string;
  sent: number;
  total: number;
  status: "pending" | "sending" | "sent" | "stopped" | "failed" | "unknown";
  message: string;
};

function lines(text: string) {
  return text.replace(/\r\n/g, "\n").replace(/\n$/, "").split("\n");
}

export function commandError(text: string) {
  if (!text.trim()) return "请填写命令";
  if (text.length > 8192) return "每个会话最多 8192 个字符";
  const commands = lines(text);
  if (commands.length > 100) return "每个会话最多 100 行";
  if (commands.some((line) => !line.trim())) return "请删除空行";
  if (commands.some((line) => /[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/u.test(line)))
    return "请移除制表符、控制字符和隐藏格式符";
  return "";
}

function stateError({ tab, attempt }: DeploymentItem) {
  if (tab.profile.config.kind === "RDP") return "远程桌面不支持文本命令";
  if (
    tab.state.status !== "已连接" ||
    tab.state.challenge ||
    tab.attempt() !== attempt
  )
    return "连接已变化，请重新选择会话";
  return "";
}

function promptError(line: string) {
  if (
    /(?:password|passphrase|login|user\s*name|密码|口令|用户名)\s*[:：]\s*$/i.test(
      line,
    )
  )
    return "请先完成登录或认证";
  if (
    /(?:--\s*more\b|press (?:any key|enter|return)|[[(]\s*(?:y(?:es)?\s*\/\s*n(?:o)?|confirm)|是否继续|按任意键|[?？])/i.test(
      line,
    )
  )
    return "终端正在等待交互，请手动处理";
  return "";
}

// Recognize common idle CLI prompts. Reject continuations and text typed
// after a prompt even if that text happens to end in another prompt marker.
function ready(line: string) {
  const text = line.trim();
  if (/^>+$|[>#$❯»]\s+\S|\d%$/.test(text)) return false;
  return /[>#$%❯»]$/.test(text) || /^(?:HRP_[MS])?\[[^\]\s]+\]$/i.test(text);
}

export function deploymentError(item: DeploymentItem) {
  const error = commandError(item.text) || stateError(item);
  if (error) return error;
  if (item.tab.inputPending()) return "终端还有输入正在发送";
  const line = item.tab.prompt();
  return (
    promptError(line) || (ready(line) ? "" : "请先让终端回到空闲命令提示符")
  );
}

// Only check explicit CLI rejection messages in newly observed output. A new
// prompt is a pacing signal, not proof of execution or configuration success.
function rejected(before: string, after: string) {
  const errors =
    /^\s*(?:%\s*(?:Invalid input|Ambiguous command|Incomplete command|Unrecognized command)|Error:|错误[:：])/gim;
  const tail = before.slice(-256);
  const overlap = after.indexOf(tail);
  if (overlap >= 0) return errors.test(after.slice(overlap + tail.length));
  return (
    (after.match(errors)?.length ?? 0) > (before.match(errors)?.length ?? 0)
  );
}

function wait(ms: number, signal: AbortSignal, write?: Promise<boolean>) {
  return new Promise<boolean | undefined>((resolve) => {
    const stop = () => finish(undefined);
    const timer = setTimeout(stop, ms);
    function finish(result: boolean | undefined) {
      clearTimeout(timer);
      signal.removeEventListener("abort", stop);
      resolve(result);
    }
    signal.addEventListener("abort", stop, { once: true });
    if (signal.aborted) stop();
    write?.then(finish, stop);
  });
}

async function dispatch(
  item: DeploymentItem,
  result: DeploymentResult,
  signal: AbortSignal,
  allowed: () => boolean,
  deadline: number,
) {
  const { tab } = item;
  const stop = (
    message: string,
    status: DeploymentResult["status"] = "stopped",
  ) => {
    result.status = status;
    result.message = message;
  };
  const blocked = (): string => {
    if (signal.aborted) return signal.reason || "已停止后续下发";
    if (!allowed()) return "下发条件已变化";
    if (performance.now() >= deadline) return "下发超时";
    return stateError(item);
  };
  const remaining = () => Math.min(STEP_MS, deadline - performance.now());
  const error = blocked() || deploymentError(item);
  if (error) return stop(error);
  result.status = "sending";
  result.message = "正在下发";
  for (const command of lines(item.text)) {
    const version = tab.outputVersion();
    const before = tab.snapshot(4096).text;
    const expires = performance.now() + remaining();
    let open = true;
    // Session.input serializes behind existing input. Recheck on dequeue and
    // revoke the callback on cancellation or timeout, including late dequeues.
    const valid = () => {
      if (
        !open ||
        performance.now() >= expires ||
        blocked() ||
        tab.outputVersion() !== version
      )
        return false;
      const prompt = tab.prompt();
      return ready(prompt) && !promptError(prompt);
    };
    const ok = await wait(
      remaining(),
      signal,
      tab.input(command + "\r", valid),
    );
    open = false;
    if (ok === undefined)
      return stop("本行发送结果未知，请核对终端", "unknown");
    if (!ok) return stop(blocked() || "输入未确认，请核对终端", "failed");
    result.sent++;

    const until = performance.now() + remaining();
    for (;;) {
      await wait(POLL_MS, signal);
      const reason = blocked();
      if (reason) return stop(reason);
      const prompt = tab.prompt();
      const interactive = promptError(prompt);
      if (interactive) return stop(interactive);
      if (tab.inputPending()) return stop("终端有其他输入");
      if (performance.now() >= until)
        return stop("未见新的命令提示符，请核对终端", "unknown");
      if (tab.outputVersion() !== version && ready(prompt)) {
        const after = tab.snapshot(4096).text;
        if (rejected(before, after))
          return stop("发现设备报错，请核对终端", "failed");
        if (after !== before) break;
      }
    }
  }
  result.status = "sent";
  result.message = "已发送，请核对终端回显";
}

export function createAgentDeployment() {
  const running = ref(false);
  const results = ref<DeploymentResult[]>([]);
  let active: AbortController | undefined;
  function cancel(reason = "已停止后续下发") {
    active?.abort(reason);
  }
  async function run(items: readonly DeploymentItem[], allowed: () => boolean) {
    if (running.value || !items.length) return;
    const batch = items
      .slice(0, MAX_DEPLOY_TARGETS)
      .map(({ tab, attempt, text }) => ({ tab, attempt, text }));
    const invalid =
      items.length > MAX_DEPLOY_TARGETS
        ? "每次最多选择 8 个会话"
        : new Set(batch.map(({ tab }) => tab.id)).size !== batch.length
          ? "目标会话重复"
          : "";
    results.value = batch.map(({ tab, attempt, text }) => ({
      id: tab.id,
      attempt,
      label: tab.label,
      sent: 0,
      total: lines(text).length,
      status: invalid ? "failed" : "pending",
      message: invalid || "等待下发",
    }));
    if (invalid) return;
    const controller = (active = new AbortController());
    running.value = true;
    const deadline = performance.now() + BATCH_MS;
    try {
      await Promise.all(
        batch.map(async (item, i) => {
          const result = results.value[i];
          try {
            await dispatch(item, result, controller.signal, allowed, deadline);
          } catch {
            result.status = "unknown";
            result.message = "下发中断，请核对终端";
          }
        }),
      );
    } finally {
      active = undefined;
      running.value = false;
    }
  }
  return { results, running, run, cancel };
}
