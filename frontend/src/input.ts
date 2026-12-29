import { computed, ref, shallowRef, watch, onUnmounted, type Ref } from "vue";
import type { Session } from "./terminal";
import { prefs } from "./appearance";
import { validCommand, type Quick } from "./keys";

type Member = { tab: Session; attempt: number };
type Plan = {
  command: Quick;
  members: Member[];
  source: Session;
  group: Member[] | undefined;
};
const requiresReview = (plan: Plan) =>
  plan.command.confirm || plan.command.text.includes("\n") || !!plan.group;
const snapshot = (tabs: Session[]) =>
  tabs.map((tab) => ({ tab, attempt: tab.attempt() }));
const online = (tab: Session) =>
  tab.profile.config.kind !== "RDP" &&
  tab.state.status === "已连接" &&
  !tab.state.challenge;
const authenticating = (tab: Session) =>
  /(?:password|passphrase|login|username|密码|口令|用户名)\s*[:：]\s*$/i.test(
    tab.prompt?.() ?? "",
  );
const interactive = (tab: Session) =>
  /(?:--\s*more\s*--|----\s*more|press (?:any key|enter|return)|\[(?:y\/n|confirm)\]|\(y\/n\)|是否继续|按任意键)/i.test(
    tab.prompt?.() ?? "",
  );
// A tab can reconnect in place. Identity alone cannot authorize a delayed write.
const ready = (m: Member) => online(m.tab) && m.attempt === m.tab.attempt();

export function useInput(
  current: Ref<Session | undefined>,
  visible: Ref<Session[]>,
  notify: (msg: string) => void,
) {
  const group = shallowRef<Member[]>(),
    review = shallowRef<Plan>(),
    running = ref<{ name: string; index: number; count: number }>(),
    paused = ref(false);
  let generation = 0,
    wake: (() => void) | undefined;
  const recipients = () => group.value;
  const synced = computed(() => !!group.value);
  function stop() {
    review.value = undefined;
    generation++;
    running.value = undefined;
    paused.value = false;
    wake?.();
  }
  function off(reason?: string) {
    const active = group.value || review.value || running.value;
    group.value = undefined;
    stop();
    if (active && reason) notify(reason);
  }
  function toggle() {
    if (group.value) {
      off();
      return;
    }
    if (visible.value.length < 2) return notify("请先平铺至少两个文本会话");
    if (!visible.value.every(online) || visible.value.some(authenticating))
      return notify("请等待所有分区完成连接和登录");
    stop();
    group.value = snapshot(visible.value);
  }
  watch(
    () =>
      visible.value
        .map((t) => [t.id, t.state.status, t.state.challenge])
        .flat()
        .join("|"),
    () => {
      off("分区或连接已变化，已停止同步与发送");
    },
    { flush: "sync" },
  );
  watch(
    current,
    () => {
      if (running.value || review.value) stop();
    },
    { flush: "sync" },
  );
  onUnmounted(() => off());
  function safe(members: Member[]) {
    return members.every(
      (m) =>
        ready(m) && visible.value.includes(m.tab) && !authenticating(m.tab),
    );
  }
  function failed(id: number) {
    if (
      group.value?.some((m) => m.tab.id === id) ||
      (running.value && current.value?.id === id)
    )
      off("发送异常，已停止同步与发送，请检查各会话");
  }
  let pasting = false;
  function interruptBatch() {
    if (running.value && !paused.value) {
      stop();
      notify("已停止后续命令");
    }
  }
  function paste(t: Session, value: string) {
    if (t !== current.value) return;
    interruptBatch();
    const members = group.value;
    if (!members) return t.paste(value);
    if (!safe(members)) return off("目标状态已变化，已取消同步粘贴");
    pasting = true;
    try {
      for (const m of members) {
        if (group.value !== members) break;
        m.tab.paste(value);
      }
    } finally {
      pasting = false;
    }
  }
  function mirror(id: number, data: string, backspace?: boolean) {
    const members = group.value;
    if (pasting || id !== current.value?.id) return;
    interruptBatch();
    if (!members) return;
    if (!safe(members)) return off("登录提示或连接变化，已停止同步输入");
    for (const member of members) {
      const { tab } = member;
      if (tab.id === id) continue;
      const del = ["SSH", "Terminal"].includes(tab.profile.config.kind);
      const text =
        backspace === undefined
          ? data
          : String.fromCharCode(del !== backspace ? 127 : 8);
      void tab
        .input(
          text,
          () =>
            group.value === members && ready(member) && !authenticating(tab),
        )
        .then((ok) => {
          if (!ok && group.value === members) failed(tab.id);
        });
    }
  }
  function request(source: Session, slot: number) {
    if (running.value || review.value) return;
    const c = prefs.commands[slot];
    if (!c || !validCommand(c)) return;
    const plan: Plan = {
      source,
      command: { ...c },
      members: group.value ?? snapshot([source]),
      group: group.value,
    };
    if (!safe(plan.members) || source !== current.value)
      return notify("请先连接并完成登录");
    if (requiresReview(plan)) review.value = plan;
    else void execute(plan);
  }
  function delay(ms: number) {
    return new Promise<void>((resolve) => {
      const timer = window.setTimeout(() => wake?.(), ms);
      wake = () => {
        clearTimeout(timer);
        wake = undefined;
        resolve();
      };
    });
  }
  async function execute(plan: Plan) {
    if (requiresReview(plan) && review.value !== plan) return;
    review.value = undefined;
    const { source, command: c, members } = plan;
    const token = ++generation;
    const valid = () =>
      token === generation &&
      plan.group === group.value &&
      source === current.value &&
      safe(members);
    const lines = c.text.replace(/\n$/, "").split("\n");
    try {
      for (let i = 0; i < lines.length; i++) {
        if (!valid()) {
          if (token === generation) off("目标状态已变化，已停止发送");
          return;
        }
        running.value = { name: c.name, index: i + 1, count: lines.length };
        if (members.some((m) => interactive(m.tab))) {
          paused.value = true;
          await new Promise<void>((resolve) => {
            wake = () => {
              wake = undefined;
              resolve();
            };
          });
          if (!valid()) {
            if (token === generation) off("目标状态已变化，已停止发送");
            return;
          }
          paused.value = false;
        }
        const sent = await Promise.all(
          members.map((m) =>
            m.tab.input(lines[i] + (c.enter ? "\r" : ""), valid),
          ),
        );
        if (token !== generation) return;
        if (sent.includes(false))
          return off("部分命令未发送，已停止，请检查各会话");
        if (i < lines.length - 1) await delay(c.delay);
      }
    } catch {
      if (token === generation) off("发送失败，已停止");
    } finally {
      if (token === generation) stop();
    }
  }
  return {
    synced,
    recipients,
    review,
    running,
    paused,
    toggle,
    off,
    stop,
    resume: () => wake?.(),
    mirror,
    failed,
    paste,
    request,
    execute,
  };
}
