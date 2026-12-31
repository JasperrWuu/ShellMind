// @vitest-environment jsdom
import { beforeAll, afterEach, expect, it, vi } from "vitest";
import { mount, flushPromises, type VueWrapper } from "@vue/test-utils";
import { invoke } from "@tauri-apps/api/core";
import AgentPanel from "../src/AgentPanel.vue";
import { historyPreview } from "../src/liveAgent";
import { parseSkill, Mcp, type Server } from "../src/agentServices";
import type { Session } from "../src/terminal";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const api = vi.mocked(invoke);
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});
let w: VueWrapper;
afterEach(() => {
  vi.unstubAllGlobals();
  w?.unmount();
  api.mockReset();
  document.body.innerHTML = "";
});
const tab = (id: number) =>
  ({
    id,
    attempt: () => 1,
    label: "SW" + id,
    inputPending: () => false,
    prompt: () => "<SW" + id + ">",
    outputVersion: () => 1,
    snapshot: () => ({ text: "seen" + id }),
    state: { status: "已连接" },
    profile: { config: { kind: "SSH", host: "192.0.2." + id, port: 22 } },
  }) as unknown as Session;
const tool = (name: string, args: object) => ({
  role: "assistant",
  content: null,
  tool_calls: [
    {
      id: name,
      type: "function",
      function: { name, arguments: JSON.stringify(args) },
    },
  ],
});
const answer = { role: "assistant", content: "已核对两台设备" };
async function click(selector: string) {
  await w.get(selector).trigger("click");
  await flushPromises();
}
async function start(
  steps: unknown[],
  endpoint = "https://example.org/v1/chat/completions",
  risk = "read",
) {
  const tabs = [tab(1), tab(2)];
  api.mockImplementation(async (name) => {
    if (name === "load_agent")
      return { endpoint, models: ["model"], hasKey: false };
    if (name === "model_step") return steps.shift();
    if (name === "command_risk") return risk;
    if (name === "execute_command") return 42;
    if (name === "get_command")
      return {
        commandId: 42,
        output: "SW2 evidence",
        status: "completed",
        outcome: "succeeded",
      };
    return null;
  });
  w = mount(AgentPanel, {
    attachTo: document.body,
    props: { modal: false, tabs, visible: true, current: tabs[0] },
  });
  await flushPromises();
  await w.get('[aria-label="任务目标"]').setValue("核对配置");
  await click(".compose-row .go");
  expect(w.get(".agent-sheet").text()).toContain("确认真实任务");
  expect(api).toHaveBeenCalledTimes(1);
}
it("sends one approved scope, then feeds a selected screen and one matching command result back to the provider", async () => {
  await start([
    tool("read_screen", { target: "1.1" }),
    tool("execute_command", {
      target: "2.1",
      command: "display version",
      reason: "核实",
    }),
    answer,
  ]);
  await click(".agent-sheet .primary");
  await vi.waitFor(() => expect(w.text()).toContain("已核对两台设备"));
  const inputs = api.mock.calls.filter(([n]) => n === "execute_command");
  expect(inputs).toHaveLength(1);
  expect(inputs[0][1]).toMatchObject({
    request: { target: { session: 2, attempt: 1 } },
    approved: false,
  });
  const turns = api.mock.calls.filter(([n]) => n === "model_step");
  expect(turns).toHaveLength(3);
  expect(JSON.stringify(turns[2])).toContain("SW2 evidence");
  expect(JSON.stringify(turns[2])).toContain("seen1");
  expect(api).toHaveBeenCalledWith("stop_run", expect.anything());
});
it("requires explicit HTTP consent and a separate review for writes, cancelling a pending approval sends nothing", async () => {
  await start(
    [
      tool("execute_command", {
        target: "1.1",
        command: "system-view",
        reason: "变更",
      }),
    ],
    "http://192.0.2.9/v1/chat/completions",
    "change",
  );
  expect(
    w.get<HTMLButtonElement>(".agent-sheet .primary").element.disabled,
  ).toBe(true);
  await w.findAll(".agent-sheet input[type=checkbox]").at(-1)!.setValue(true);
  await click(".agent-sheet .primary");
  expect(w.text()).toContain("待批准");
  await click(".task-controls .primary");
  expect(w.get(".agent-sheet").text()).toContain("system-view");
  await click(".agent-sheet .actions button:nth-child(2)");
  expect(api.mock.calls.some(([name]) => name === "execute_command")).toBe(
    false,
  );
  expect(w.text()).toContain("待恢复");
});
it("rejects a malformed batch before submitting the first command", async () => {
  const batch = tool("execute_command", {
    target: "2.1",
    command: "display version",
    reason: "核实",
  });
  batch.tool_calls.push(...tool("read_screen", { target: 1 }).tool_calls);
  await start([batch]);
  await click(".agent-sheet .primary");
  expect(w.text()).toContain("工具参数不符合定义");
  expect(api.mock.calls.some(([name]) => name === "execute_command")).toBe(
    false,
  );
});
it("blocks commands outside the selected target scope", async () => {
  await start([
    tool("execute_command", {
      target: "2.1",
      command: "display version",
      reason: "核实",
    }),
  ]);
  await w.findAll(".agent-sheet input[type=checkbox]")[1].setValue(false);
  await click(".agent-sheet .primary");
  expect(w.text()).toContain("不在授权范围");
  expect(api.mock.calls.some(([name]) => name === "execute_command")).toBe(
    false,
  );
});
it("retains evidence and stops model requests after manual takeover", async () => {
  let complete!: (a: unknown) => void;
  await start([new Promise((r) => (complete = r))]);
  await click(".agent-sheet .primary");
  await click(".task-controls button:nth-child(2)");
  complete(
    tool("execute_command", { target: "1.1", command: "display clock" }),
  );
  await flushPromises();
  expect(w.text()).toContain("已接管");
  expect(api.mock.calls.some(([name]) => name === "execute_command")).toBe(
    false,
  );
});
it("merges independent read-only subagents and never exposes write tools to them", async () => {
  await start([
    tool("delegate", {
      goals: ["inspect left", "inspect right"],
      targets: ["1.1", "2.1"],
    }),
    { ...answer, content: "left" },
    { ...answer, content: "right" },
    answer,
  ]);
  await click(".agent-sheet .primary");
  expect(w.text()).toContain("已核对两台设备");
  const calls = api.mock.calls.filter(([n]) => n === "model_step");
  expect(calls).toHaveLength(4);
  for (const [, data] of calls.slice(1, 3)) {
    const names = (
      data as { tools: { function: { name: string } }[] }
    ).tools.map((t) => t.function.name);
    expect(names).not.toContain("python");
    expect(names).not.toContain("delegate");
  }
  expect(JSON.stringify(calls.at(-1))).toContain("left");
  expect(JSON.stringify(calls.at(-1))).toContain("right");
});
it("reopens interrupted steps without reusing an approval, connection or command", async () => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  const saved = {
    jobs: [
      {
        id: "before",
        title: "恢复测试",
        created: "之前",
        state: "待批准",
        devices: [],
        endpoint: "https://example.org/v1/chat/completions",
        mode: 1,
        revision: 1,
        steps: [{ pending: true, label: "动作", result: "" }],
      },
    ],
  };
  api.mockImplementation(async (name) =>
    name === "task_storage"
      ? JSON.stringify(saved)
      : name === "load_agent"
        ? { endpoint: saved.jobs[0].endpoint, models: ["model"], hasKey: false }
        : null,
  );
  w = mount(AgentPanel, { props: { tabs: [], visible: true, modal: false } });
  await flushPromises();
  await click('[aria-label="任务记录"]');
  expect(w.text()).toContain("待恢复");
  await click(".job-item button");
  expect(w.text()).toContain("执行结果未知");
  expect(
    api.mock.calls.every(([n]) => n === "task_storage" || n === "load_agent"),
  ).toBe(true);
});
it("keeps a second run independent when the first provider call is pending", async () => {
  let finish!: (reply: unknown) => void;
  await start([new Promise((r) => (finish = r)), answer]);
  await click(".agent-sheet .primary");
  await click('[aria-label="新任务"]');
  await w.get('[aria-label="任务目标"]').setValue("独立任务");
  await click(".compose-row .go");
  await click(".agent-sheet .primary");
  expect(w.text()).toContain("已核对两台设备");
  finish({ ...answer, content: "第一项" });
  await flushPromises();
  expect(w.text()).not.toContain("第一项");
  await click('[aria-label="任务记录"]');
  expect(w.findAll(".job-item")).toHaveLength(2);
  await click(".job-item:nth-of-type(3) button");
  expect(w.text()).toContain("第一项");
});
it("keeps the next unread entry reachable in both directions for large tool responses", () => {
  const page = {
    target: { session: 1, attempt: 1 },
    highWatermark: 5,
    nextCursor: 5,
    gaps: [],
    hasMore: false,
    entries: [1, 2, 3, 4, 5].map((seq) => ({
      seq,
      time: seq,
      text: "x".repeat(7000),
      kind: "output",
    })),
  };
  expect(historyPreview(page, true)).toMatchObject({
    nextCursor: 2,
    hasMore: true,
    firstSeq: 1,
    lastSeq: 2,
  });
  expect(historyPreview(page, false)).toMatchObject({
    nextCursor: 4,
    hasMore: true,
    firstSeq: 4,
    lastSeq: 5,
  });
  expect(page.entries).toHaveLength(5);
});
it("does not interrupt an unrelated task when a different task adds a memory", async () => {
  let finish!: (reply: unknown) => void;
  await start([
    new Promise((r) => (finish = r)),
    tool("remember", { text: "测试环境" }),
    answer,
  ]);
  await click(".agent-sheet .primary");
  await click('[aria-label="新任务"]');
  await w.get('[aria-label="任务目标"]').setValue("新记忆");
  await click(".compose-row .go");
  await click(".agent-sheet .primary");
  await click(".task-controls .primary");
  await click(".agent-sheet .actions .primary");
  expect(w.text()).toContain("已保存");
  finish({ ...answer, content: "独立处理结束" });
  await flushPromises();
  await click('[aria-label="任务记录"]');
  await click(".job-item:nth-of-type(3) button");
  expect(w.text()).toContain("独立处理结束");
});
it("marks a configuration step without a follow-up query for verification", async () => {
  await start(
    [
      tool("execute_command", {
        target: "1.1",
        command: "port trunk allow-pass vlan 100",
        reason: "变更",
      }),
      answer,
    ],
    undefined,
    "change",
  );
  await click(".agent-sheet .primary");
  await click(".task-controls .primary");
  await click(".agent-sheet .actions .primary");
  await vi.waitFor(() => expect(w.text()).toContain("尚无变更后的查询证据"));
  expect(w.text()).toContain("待恢复");
});
it("loads named Skill metadata and rejects unlabelled sources", () => {
  expect(
    parseSkill(
      "a",
      "---\r\nname: uplink\r\ndescription: 检查\r\n---\r\n对照现场",
    ),
  ).toMatchObject({ name: "uplink", description: "检查", body: "对照现场" });
  expect(() => parseSkill("a", "malformed")).toThrow();
});
it("refuses a changed MCP tool before calling the service", async () => {
  const item = { name: "check", kind: "tools" as const, description: "query" };
  const service = { id: "one", items: [item] } as Server;
  api
    .mockResolvedValueOnce({
      capabilities: { tools: {} },
      protocolVersion: "2025-06-18",
    })
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce({
      tools: [{ name: "check", description: "changed" }],
    });
  const m = new Mcp(service);
  await expect(m.use(item, {})).rejects.toThrow("工具定义已变化");
  expect(api).toHaveBeenCalledTimes(3);
});
