// @vitest-environment jsdom
import { beforeAll, beforeEach, afterEach, expect, it, vi } from "vitest";
import { mount, type VueWrapper } from "@vue/test-utils";
import { nextTick } from "vue";
import { invoke } from "@tauri-apps/api/core";
import AgentPanel from "../src/AgentPanel.vue";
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
async function click(s: string) {
  await w.get(s).trigger("click");
}
async function start(i = 1) {
  await click(".examples button:nth-child(" + i + ")");
  await click(".agent-sheet .primary");
  await nextTick();
}
async function time(ms: number) {
  await vi.advanceTimersByTimeAsync(ms);
  await nextTick();
}
beforeEach(async () => {
  vi.useFakeTimers();
  api.mockReset().mockResolvedValue(null);
  document.body.innerHTML = '<div id="agent-sandbox"></div>';
  w = mount(AgentPanel, {
    attachTo: document.body,
    props: { tabs: [], modal: false, stage: true, visible: true },
  });
  await nextTick();
});
afterEach(() => {
  w.unmount();
  document.body.innerHTML = "";
  vi.useRealTimers();
});
it("runs the approval path without model or terminal calls, preserving per-device evidence", async () => {
  await start();
  expect(w.get(".run-info").text()).toContain("运行中");
  await time(6000);
  expect(w.get(".run-info").text()).toContain("待批准");
  expect(w.findAll(".step.done")).toHaveLength(4);
  expect(document.querySelector(".demo-output")?.textContent).toContain(
    "vlan 10 20",
  );
  await click(".step.done");
  expect(w.get(".step-detail").text()).toContain("192.0.2.10");
  await click(".review-actions .primary");
  expect(
    w.get<HTMLButtonElement>(".agent-sheet .primary").element.disabled,
  ).toBe(true);
  await w.get(".target-row input").setValue(true);
  await click(".agent-sheet .primary");
  await time(3000);
  expect(w.get(".task-text").text()).toContain("两端配置一致");
  await click(".task-controls .secondary");
  expect(w.get(".agent-sheet pre").text()).toContain("VLAN 100");
  expect(api.mock.calls.map(([cmd]) => cmd)).toEqual(["load_agent"]);
});
it("pauses, hands off, recovers and stops while a second task waits for the target", async () => {
  await start();
  await click('[aria-label="新任务"]');
  await start(2);
  expect(w.get(".run-info").text()).toContain("等待会话");
  await click('[aria-label="任务记录"]');
  await click(".job-item:last-child button");
  await click(".task-controls .sheet-line button:nth-child(2)");
  await time(9000);
  expect(w.get(".run-info").text()).toContain("已接管");
  await click(".task-controls button");
  await click(".task-text .quiet");
  expect(w.get(".run-info").text()).toContain("等待恢复");
  await click(".task-text .quiet");
  await click(".task-controls .stop");
  expect(w.get(".run-info").text()).toContain("停止中");
  expect(
    w.get<HTMLButtonElement>(".task-controls .stop").element.disabled,
  ).toBe(true);
  await time(10000);
  expect(w.get(".run-info").text()).toContain("已停止");
  await click('[aria-label="任务记录"]');
  expect(w.findAll(".job-item")).toHaveLength(2);
  expect(w.get(".studio-list").text()).toContain("已完成");
});
it("uses the read-only path and retains a typed draft across a cancelled example and tab switches", async () => {
  const field = w.get<HTMLTextAreaElement>('[aria-label="任务目标"]');
  await field.setValue("要保留的草稿");
  await field.trigger("keydown", { key: "Enter", isComposing: true });
  expect(w.find(".agent-sheet").exists()).toBe(false);
  await click(".examples button");
  await w.get("dialog").trigger("cancel");
  await click(".views button:last-child");
  await click(".views button");
  expect(field.element.value).toBe("要保留的草稿");
  await click("[data-trigger=mode]");
  await click(".mode-menu button");
  await start();
  await time(9000);
  expect(w.get(".task-text").text()).toContain("未修改");
  expect(w.find(".review-actions").exists()).toBe(false);
});
it("keeps scope changes local until confirmed and exits the menu via Escape", async () => {
  await click("[data-trigger=add]");
  await w.get(".dock-menu").trigger("keydown", { key: "Escape" });
  expect(w.find(".dock-menu").exists()).toBe(false);
  expect(document.activeElement).toBe(w.get("[data-trigger=add]").element);
  await click('[aria-label="任务访问范围"]');
  for (const box of w.findAll(".target-row input")) await box.setValue(false);
  expect(
    w.get<HTMLButtonElement>(".agent-sheet .primary").element.disabled,
  ).toBe(true);
  await w.get("dialog").trigger("cancel");
  await start();
  expect(w.get(".step").text()).toContain("2 个子任务");
  await click(".task-controls button");
  await time(9000);
  expect(w.get(".run-info").text()).toContain("已暂停");
  await click(".task-controls button");
  await time(6000);
  await click(".review-actions .quiet");
  expect(w.get(".task-text").text()).toContain("未修改");
});
it("keeps completed steps when stopped in the middle of a command", async () => {
  await start();
  await time(2800);
  await click(".task-controls .stop");
  await time(1000);
  expect(w.get(".run-info").text()).toContain("已停止");
  expect(w.findAll(".step.done")).toHaveLength(1);
  await click(".step.done");
  expect(w.get(".step-detail pre").text()).toContain("Protocol");
});
it.each([true, false])(
  "uses the selected devices for the Python example and editor (include SW1: %s)",
  async (includeFirst) => {
    await click(".examples button:nth-child(3)");
    if (!includeFirst) await w.get(".target-row input").setValue(false);
    await click(".agent-sheet .primary");
    await click(".timeline .step:nth-of-type(2)");
    const script = w.get(".agent-sheet pre").text();
    expect(script).toContain("SW2");
    expect(script.includes("SW1")).toBe(includeFirst);
    await w.get("dialog").trigger("cancel");
    await time(7000);
    await click(".task-text .quiet");
    expect(
      w.get<HTMLTextAreaElement>(".tool-sheet textarea").element.value,
    ).toBe(script);
    expect(w.get(".runner").text().includes("SW1")).toBe(includeFirst);
    expect(w.get(".runner").text()).toContain("SW2");
  },
);
it("renders memory as text, keeps the editor draft and cancels script playback on close", async () => {
  await click(".tools-link");
  await click(".tool-tabs button:nth-child(2)");
  await w.get(".tool-sheet textarea").setValue('<img src="remote">');
  await w.get(".tool-sheet form").trigger("submit");
  expect(w.get(".note-row").text()).toContain("<img");
  expect(w.find(".note-row img").exists()).toBe(false);
  await click(".tool-tabs button:nth-child(3)");
  await w.get(".tool-sheet textarea").setValue("print(123)");
  await click(".runner button");
  await time(200);
  expect(w.find("progress").exists()).toBe(true);
  await w.get(".tool-sheet").trigger("cancel");
  await click(".tools-link");
  await click(".tool-tabs button:nth-child(3)");
  expect(w.get<HTMLTextAreaElement>(".tool-sheet textarea").element.value).toBe(
    "print(123)",
  );
  expect(w.find("progress").exists()).toBe(false);
  expect(api).toHaveBeenCalledOnce();
});
