// Local, deterministic fixtures for the interaction design. No IPC, model or terminal handles.
import { computed, onUnmounted, ref, watch } from "vue";

export const modes = [
  { name: "只读", icon: "Eye", hint: "只查询状态和读取回显" },
  { name: "Agent", icon: "Sparkles", hint: "自动排查，变更前请你批准" },
  {
    name: "自主",
    icon: "ShieldCheck",
    hint: "普通变更自动执行，高风险需批准",
  },
] as const;
export const examples = [
  {
    label: "排查办公网连接异常",
    icon: "Panes",
    text: "排查办公网无法访问网关的原因，核对两端配置并修复。",
  },
  {
    label: "对比上联接口配置",
    icon: "ArrowDownUp",
    text: "对比两台交换机的上联接口，列出 VLAN 配置差异。",
  },
  {
    label: "用 Python 采集 CPU 使用率",
    icon: "LogFile",
    text: "用 Python 每 5 秒采集一次 CPU 使用率，共 100 次，生成报告。",
  },
];
export const devices = [
  { name: "SW1", addr: "192.0.2.10:22", role: "核心交换机" },
  { name: "SW2", addr: "192.0.2.11:22", role: "接入交换机" },
];
export type Resource = {
  localOnly?: boolean;
  name: string;
  text?: string;
  file?: File;
  source?: string;
};
export type Library = {
  path?: string;
  id: number;
  name: string;
  files: File[];
  enabled: boolean;
  local: boolean;
};
export type Note = {
  text: string;
  enabled: boolean;
  device?: string;
  source?: string;
  updated?: string;
};
export type Stage =
  | "queued"
  | "running"
  | "review"
  | "paused"
  | "taken"
  | "stopping"
  | "stopped"
  | "done"
  | "offline";
export const labels: Record<Stage, string> = {
  queued: "等待会话",
  running: "运行中",
  review: "待批准",
  paused: "已暂停",
  taken: "已接管",
  stopping: "停止中",
  stopped: "已停止",
  done: "已完成",
  offline: "等待恢复",
};
export type Step = {
  title: string;
  device: number;
  command: string;
  output: string;
  ms: number;
  group?: string;
  change?: boolean;
};
export type Job = {
  id: number;
  title: string;
  scenario: number;
  mode: number;
  targets: number[];
  files: Resource[];
  model: string;
  status: Stage;
  steps: Step[];
  cursor: number;
  approved: boolean;
  notes: string[];
  selected: number;
  follow: boolean;
  started: string;
  editor?: PythonDraft;
};
export const change =
  "system-view\ninterface GigabitEthernet0/0/1\nport trunk allow-pass vlan 100\nreturn";
export type PythonDraft = { targets: number[]; script: string; saved: string };
export function scriptFor(targets: number[]) {
  const names = JSON.stringify(targets.map((d) => devices[d].name));
  return `from shellmind import task

devices = [task.target(name) for name in ${names}]
for i in range(100):
    for device in devices:
        task.check_cancelled()
        result = device.execute("display cpu-usage")
        if result.outcome != "succeeded":
            raise RuntimeError(result.command_id)
        task.record(sample=i + 1, command_id=result.command_id, text=result.output)
    if i < 99:
        task.wait(seconds=5)`;
}
export function pythonDraft(targets: number[]): PythonDraft {
  return { targets, script: scriptFor(targets), saved: "" };
}
const uplink = "GigabitEthernet0/0/1";
const query = "display current-configuration interface " + uplink;
export function plan(
  scenario: number,
  targets: number[],
  mode: number,
): Step[] {
  const steps: Step[] = [];
  for (const d of targets) {
    const name = devices[d].name;
    steps.push(
      scenario === 2
        ? {
            title: "采集 CPU 使用率",
            device: d,
            command: "display cpu-usage",
            output:
              "100 samples · 5 s\nMin 12%   Avg " +
              (d ? 24 : 19) +
              "%   Max 38%",
            ms: 500000,
            group: "Python 采集",
          }
        : {
            title: "检查接口状态",
            device: d,
            command: "display interface brief",
            output:
              "Interface                 PHY   Protocol\nGE0/0/1                   up    up\nGE0/0/2                   down  down",
            ms: 286 + d * 42,
            group: name + " 接口检查",
          },
    );
  }
  if (scenario === 2) return steps;
  for (const d of targets)
    steps.push({
      title: "读取上联配置",
      device: d,
      command: query,
      output:
        "#\ninterface " +
        uplink +
        "\n port link-type trunk\n port trunk allow-pass vlan " +
        (d ? "10 20" : "10 20 100") +
        "\n#\nreturn",
      ms: 350 + d * 17,
      group: devices[d].name + " 接口检查",
    });
  if (scenario === 0 && mode !== 0 && targets.length === 2) {
    steps.push({
      title: "放行 VLAN 100",
      device: 1,
      command: change,
      output: "[SW2-GigabitEthernet0/0/1] return\n<SW2>",
      ms: 462,
      change: true,
    });
    steps.push({
      title: "复核上联配置",
      device: 1,
      command: query,
      output: "interface " + uplink + "\n port trunk allow-pass vlan 10 20 100",
      ms: 292,
    });
  }
  return steps;
}
export function conclusion(job: Job) {
  if (job.scenario === 2)
    return "每台设备已采集 100 次。样本峰值为 38%，未见持续高负载。";
  if (job.targets.length === 1)
    return "已核对本端接口。对端不在本次范围内，无法确认两端配置是否一致。";
  if (
    job.steps.slice(0, job.cursor).some((step) => step.change) &&
    job.cursor === job.steps.length
  )
    return "SW2 已放行 VLAN 100，两端配置一致。还需从办公终端验证网关连通性。";
  return "SW1 已放行 VLAN 100，SW2 的上联仅放行 VLAN 10、20。两端配置不一致，未修改设备。";
}
export const finished = (j: Job) =>
  j.status === "done" || j.status === "stopped";
export function report(j: Job) {
  return [
    "# " + j.title,
    "ShellMind · 模拟数据",
    conclusion(j),
    ...j.steps
      .slice(0, j.cursor)
      .map(
        (s) =>
          "## " +
          devices[s.device].name +
          " · " +
          s.title +
          "\n" +
          s.command +
          "\n" +
          s.output,
      ),
  ].join("\n\n");
}
export function usePreview() {
  let id = 0;
  const jobs = ref<Job[]>([]);
  const current = ref(0);
  const job = computed(() => jobs.value.find((j) => j.id === current.value));
  const waiting = computed(
    () =>
      jobs.value.filter((j) => ["review", "offline"].includes(j.status)).length,
  );
  function start(
    data: Pick<
      Job,
      "title" | "scenario" | "mode" | "targets" | "files" | "model"
    >,
  ) {
    const steps = plan(data.scenario, data.targets, data.mode);
    jobs.value.unshift({
      ...data,
      editor: data.scenario === 2 ? pythonDraft(data.targets) : undefined,
      id: ++id,
      status: "queued",
      cursor: 0,
      approved: false,
      steps,
      follow: true,
      selected: data.targets[0],
      notes: [],
      started: new Date().toLocaleTimeString("zh-CN", { hour12: false }),
    });
    current.value = id;
  }
  function transition(j: Job, status: Stage) {
    if (finished(j) || j.status === "stopping") return;
    if (status === "stopping") {
      clearTimeout(timers.get(j.id));
      timers.delete(j.id);
    }
    j.status = status;
  }
  function advance(j: Job) {
    if (j.status !== "running") return;
    j.cursor++;
    const next = j.steps[j.cursor];
    if (!next) j.status = "done";
    else if (next.change && !j.approved && j.mode === 1) j.status = "review";
    else if (next.change) j.approved = true;
    if (next && j.follow) j.selected = next.device;
  }
  const timers = new Map<number, number>();
  // A paused job releases its example devices. Queued jobs resume oldest first.
  watch(
    () => jobs.value.map((j) => [j.id, j.status, j.cursor]),
    () => {
      const held = new Set<number>();
      for (const j of jobs.value)
        if (["running", "taken", "stopping"].includes(j.status))
          j.targets.forEach((t) => held.add(t));
      for (const j of [...jobs.value].reverse()) {
        if (j.status === "stopping") {
          if (!timers.has(j.id))
            timers.set(
              j.id,
              window.setTimeout(() => {
                timers.delete(j.id);
                j.status = "stopped";
              }, 650),
            );
          continue;
        }
        if (j.status === "queued" && !j.targets.some((t) => held.has(t))) {
          if (j.steps[j.cursor]?.change && !j.approved && j.mode === 1)
            j.status = "review";
          else {
            j.status = "running";
            j.targets.forEach((t) => held.add(t));
          }
        }
        if (j.status !== "running") {
          clearTimeout(timers.get(j.id));
          timers.delete(j.id);
          continue;
        }
        if (!timers.has(j.id))
          timers.set(
            j.id,
            window.setTimeout(
              () => {
                timers.delete(j.id);
                advance(j);
              },
              j.scenario === 2 ? 3100 : 1450,
            ),
          );
      }
    },
    { flush: "pre" },
  );
  onUnmounted(() => timers.forEach((t) => clearTimeout(t)));
  return { jobs, current, job, waiting, start, transition };
}
