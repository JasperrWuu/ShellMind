// @vitest-environment jsdom
import { it, expect, vi, afterEach } from "vitest";
import { shallowRef, reactive, defineComponent, h } from "vue";
import { mount, flushPromises } from "@vue/test-utils";
import { prefs, readAppearance } from "../src/appearance";
import {
  defaults,
  readKeys,
  conflict,
  actions,
  invalid,
  matchKey,
} from "../src/keys";
import Keys from "../src/Keys.vue";
import QuickDialog from "../src/QuickDialog.vue";
import StatusBar from "../src/StatusBar.vue";
import { workspace } from "../src/workspace";
import { useInput } from "../src/input";
import type { Session } from "../src/terminal";

HTMLElement.prototype.scrollIntoView = vi.fn();
const cmd = {
  name: "巡检",
  text: "show version",
  enter: true,
  confirm: false,
  delay: 300,
};
afterEach(() => {
  vi.useRealTimers();
  Object.assign(prefs, readAppearance(null));
});
function tab(id: number, kind = "SSH") {
  return {
    id,
    label: "FW" + id,
    profile: { config: { kind, host: "localhost", port: 22 } },
    state: reactive({ status: "已连接", challenge: null }),
    attempt: vi.fn(() => 1),
    input: vi.fn(async () => true),
    paste: vi.fn(),
    prompt: vi.fn(() => ""),
  } as unknown as Session;
}
function setup() {
  const a = tab(1),
    b = tab(2, "Telnet"),
    current = shallowRef(a),
    visible = shallowRef([a, b]);
  let input!: ReturnType<typeof useInput>;
  const w = mount(
    defineComponent({
      setup() {
        input = useInput(current, visible, vi.fn());
        return () => h("div");
      },
    }),
  );
  return { a, b, current, visible, input, w };
}
it("round trips defaults and custom commands while filtering reserved keys and control codes", () => {
  expect(readKeys(defaults)).toEqual(defaults);
  expect(defaults.RDP).toBe("");
  for (const a of actions) {
    expect(conflict(a, defaults[a.id], defaults)).toBeUndefined();
    if (a.key) expect(invalid(a.key, a.scope)).toBe("");
  }
  const loaded = readAppearance(
    JSON.stringify({
      commands: [cmd, { ...cmd, text: "x\u0003" }],
      bindings: { sync: "Alt+1", tile: "", next: "Ctrl+Alt+N" },
    }),
  );
  expect(loaded.commands).toHaveLength(10);
  expect(loaded.commands[0]).toEqual(cmd);
  expect(loaded.commands[1]).toBeNull();
  expect(loaded.bindings).toMatchObject({
    tile: "",
    sync: defaults.sync,
    next: "Ctrl+Alt+N",
  });
  expect(matchKey("F2", defaults, "terminal")).toBeUndefined();
  expect(matchKey("Alt+ArrowRight", defaults, "terminal")).toBeUndefined();
  expect(matchKey("Alt+ArrowRight", defaults, "terminal", true)).toBe(
    "nextPane",
  );
});
it("records a shortcut, shows the conflict, replaces only on request and looks up by chord", async () => {
  const w = mount(Keys, { attachTo: document.body });
  const key = (k: string) =>
    window.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: k,
        ctrlKey: true,
        shiftKey: true,
        cancelable: true,
      }),
    );
  try {
    await w.get(".bind").trigger("click");
    key("t");
    await flushPromises();
    expect(w.get(".conflict").text()).toContain("新建本地终端");
    expect(prefs.bindings.Terminal).toBe(defaults.Terminal);
    await w.get(".conflict button").trigger("click");
    expect(prefs.bindings.Terminal).toBe("");
    expect(prefs.bindings.settings).toBe("Ctrl+Shift+T");
    await w.get(".tools button").trigger("click");
    key("t");
    await flushPromises();
    expect(w.findAll(".bind")).toHaveLength(1);
    expect(w.get(".bind").text()).toContain("打开设置");
  } finally {
    w.unmount();
  }
});
it("edits a command from the bottom bar and forces Enter for multiple lines", async () => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  const w = mount(QuickDialog, { props: { slot: -1 } });
  await w.findAll(".slots button")[9].trigger("click");
  await w.get("input[type=text]").setValue("巡检");
  await w.get("input[type=checkbox]").setValue(false);
  await w.get("textarea").setValue("one\ntwo");
  await w.get("form").trigger("submit");
  expect(prefs.commands[9]).toMatchObject({
    name: "巡检",
    enter: true,
    text: "one\ntwo",
  });
  w.unmount();
});
it("keeps empty slots hidden and never runs a command on a double click", async () => {
  vi.useFakeTimers();
  const w = mount(StatusBar, {
    props: { tab: tab(1), active: true, sync: false, toast: "" },
  });
  expect(w.find(".commands").exists()).toBe(false);
  prefs.commands[0] = cmd;
  await w.vm.$nextTick();
  const button = w.get(".commands button");
  await button.trigger("click", { detail: 1 });
  await button.trigger("click", { detail: 2 });
  await button.trigger("dblclick");
  vi.advanceTimersByTime(600);
  expect(w.emitted("edit")).toEqual([[0]]);
  expect(w.emitted("run")).toBeUndefined();
  await button.trigger("click", { detail: 1 });
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "x" }));
  vi.advanceTimersByTime(600);
  expect(w.emitted("run")).toBeUndefined();
  await button.trigger("click", { detail: 1 });
  vi.advanceTimersByTime(600);
  expect(w.emitted("run")).toEqual([[0]]);
  w.unmount();
});
it("only mirrors visible input, translates Backspace and stops on membership or state changes", () => {
  const { a, b, input, visible, w } = setup();
  input.toggle();
  input.mirror(99, "x");
  input.mirror(1, "界");
  input.mirror(1, "", false);
  expect(a.input).not.toHaveBeenCalled();
  expect(b.input).toHaveBeenCalledTimes(2);
  expect(b.input).toHaveBeenLastCalledWith("\b", expect.any(Function));
  input.paste(a, "text");
  expect(a.paste).toHaveBeenCalledOnce();
  expect(b.paste).toHaveBeenCalledOnce();
  b.state.status = "已断开";
  expect(input.synced.value).toBe(false);
  b.state.status = "已连接";
  input.toggle();
  visible.value = [tab(3, "RDP")];
  expect(input.synced.value).toBe(false);
  input.toggle();
  expect(input.synced.value).toBe(false);
  w.unmount();
});
it("confirms exact recipients and never resumes delayed commands after reconnect", async () => {
  vi.useFakeTimers();
  const { a, b, input, w } = setup();
  prefs.commands[0] = { ...cmd, text: "one\ntwo" };
  input.toggle();
  input.request(a, 0);
  expect(input.review.value?.members.map((m) => m.tab.id)).toEqual([1, 2]);
  expect(a.input).not.toHaveBeenCalled();
  const sending = input.execute(input.review.value!);
  await vi.advanceTimersByTimeAsync(40);
  expect(a.input).toHaveBeenCalledWith("one\r", expect.any(Function));
  vi.mocked(b.attempt).mockReturnValue(2);
  await vi.advanceTimersByTimeAsync(500);
  await sending;
  expect(b.input).toHaveBeenCalledTimes(1);
  expect(a.input).toHaveBeenCalledTimes(1);
  expect(input.synced.value).toBe(false);
  w.unmount();
});
it.each(["paste", "key"])(
  "interrupts remaining lines on manual %s without duplicating input",
  async (method) => {
    vi.useFakeTimers();
    const { a, b, input, w } = setup();
    prefs.commands[0] = { ...cmd, text: "one\ntwo" };
    input.toggle();
    input.request(a, 0);
    const sending = input.execute(input.review.value!);
    await vi.advanceTimersByTimeAsync(40);
    if (method === "paste") input.paste(a, "manual");
    else input.mirror(a.id, "manual");
    await vi.advanceTimersByTimeAsync(500);
    await sending;
    expect(a.input).toHaveBeenCalledTimes(1);
    expect(b.input).toHaveBeenCalledTimes(method === "paste" ? 1 : 2);
    if (method === "paste")
      expect(b.paste).toHaveBeenCalledExactlyOnceWith("manual");
    else
      expect(b.input).toHaveBeenLastCalledWith("manual", expect.any(Function));
    expect(input.running.value).toBeUndefined();
    w.unmount();
  },
);
it("ignores approval of a cancelled command", async () => {
  const { a, input, w } = setup();
  prefs.commands[0] = { ...cmd, confirm: true };
  input.request(a, 0);
  const plan = input.review.value!;
  input.stop();
  await input.execute(plan);
  expect(a.input).not.toHaveBeenCalled();
  w.unmount();
});
it("prevents password broadcast and pauses before sending at a pager prompt", async () => {
  const { a, b, input, w } = setup();
  vi.mocked(b.prompt).mockReturnValue("Password: ");
  input.toggle();
  expect(input.synced.value).toBe(false);
  vi.mocked(a.prompt).mockReturnValue("--More--");
  prefs.commands[0] = cmd;
  input.request(a, 0);
  expect(input.paused.value).toBe(true);
  expect(a.input).not.toHaveBeenCalled();
  input.stop();
  await flushPromises();
  expect(a.input).not.toHaveBeenCalled();
  w.unmount();
});
it("preserves a resized text layout through RDP and never resumes sync implicitly", async () => {
  const a = tab(1),
    b = tab(2),
    rdp = tab(3, "RDP"),
    c = tab(4);
  const current = shallowRef<Session | undefined>(a),
    tabs = shallowRef([a, b, rdp, c]);
  for (const t of tabs.value) t.focus = vi.fn();
  const select = (t: Session) => {
    current.value = t;
  };
  let ws!: ReturnType<typeof workspace>, input!: ReturnType<typeof useInput>;
  const w = mount(
    defineComponent({
      setup() {
        ws = workspace(tabs, current, select, vi.fn());
        input = useInput(current, ws.visible, vi.fn());
        return () => h("div");
      },
    }),
  );
  ws.arrange();
  expect(ws.visible.value).toEqual([a, b, c]);
  const d = ws.view.value.bars[0];
  d.parent.weights = [0.45, 0.55];
  ws.equalize(ws.view.value.bars[1]);
  const before = ws.view.value.panes;
  expect(before.get(a.id)?.w).toBe(45);
  input.toggle();
  expect(input.synced.value).toBeTruthy();
  select(rdp);
  expect(ws.visible.value).toEqual([rdp]);
  expect(input.synced.value).toBe(false);
  select(b);
  expect(ws.view.value.panes).toEqual(before);
  expect(input.synced.value).toBe(false);
  ws.detach(b);
  expect(ws.visible.value).toEqual([a, c]);
  ws.zoom(c);
  expect(ws.visible.value).toEqual([c]);
  ws.zoom(c);
  expect(ws.visible.value).toEqual([a, c]);
  ws.arrange();
  expect(ws.visible.value).toEqual([c]);
  w.unmount();
});
it("cancels queued commands when a target leaves or a send fails", async () => {
  const { a, b, input, visible, w } = setup();
  prefs.commands[0] = cmd;
  input.toggle();
  input.request(a, 0);
  expect(input.review.value).toBeDefined();
  visible.value = [a];
  expect(input.review.value).toBeUndefined();
  expect(b.input).not.toHaveBeenCalled();
  visible.value = [a, b];
  input.toggle();
  vi.mocked(b.input).mockResolvedValueOnce(false);
  input.request(b, 0);
  expect(input.review.value).toBeUndefined();
  input.request(a, 0);
  await input.execute(input.review.value!);
  expect(input.synced.value).toBe(false);
  expect(input.running.value).toBeUndefined();
  w.unmount();
});
