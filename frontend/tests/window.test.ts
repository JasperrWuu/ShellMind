// @vitest-environment jsdom
import { it, expect, vi, beforeAll } from "vitest";
import { mount, flushPromises } from "@vue/test-utils";
import App from "../src/App.vue";
import { slider } from "../src/scrollbar";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "../src/rdp";
import { defaults } from "../src/connections";
import { prefs, restoreAppearance } from "../src/appearance";
import config from "../../src-tauri/tauri.conf.json";

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: async () => config.version,
}));
vi.mock("@tauri-apps/api/window", () => {
  const win = {
    onCloseRequested: vi.fn(),
    destroy: vi.fn().mockResolvedValue(undefined),
  };
  return { getCurrentWindow: () => win };
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (command: string) =>
    command === "rdp_view" ? 1 : { folders: [], profiles: [] },
  ),
}));
let sessionId = 0;
const stop = vi.fn().mockResolvedValue(undefined);
const cover = vi.fn(),
  input = vi.fn().mockResolvedValue(true),
  prompt = vi.fn(() => ""),
  paste = vi.fn(),
  connect = vi.fn();
vi.mock("../src/terminal", () => ({
  session: (profile: unknown) => ({
    profile,
    id: ++sessionId,
    label: "shell",
    host: Object.assign(document.createElement("div"), {
      className: "screen",
      tabIndex: -1,
    }),
    rdp: { cover },
    state: { status: "已连接", logPath: "" },
    async toggleLog() {
      return (this.state.logPath = this.state.logPath ? "" : "FW.txt");
    },
    focus() {
      this.host.focus();
    },
    selection: () => "",
    attempt: () => 1,
    input,
    prompt,
    async paste(value: string | Promise<string>, valid?: () => boolean) {
      const text = await value;
      if (!text || valid?.() === false) return false;
      paste(text);
      return true;
    },
    connect,
    stop,
  }),
}));
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
  HTMLElement.prototype.scrollIntoView = vi.fn();
});
it("opens appearance from the gear or Ctrl+comma only and searches installed fonts", async () => {
  const w = mount(App, { attachTo: document.body });
  await flushPromises();
  const key = (key: string, ctrlKey = true, shiftKey = false) =>
    window.dispatchEvent(
      new KeyboardEvent("keydown", {
        key,
        ctrlKey,
        shiftKey,
        cancelable: true,
      }),
    );
  key("+");
  key("=");
  key("+", true, true);
  key(",", false);
  await flushPromises();
  expect(w.find(".appearance").exists()).toBe(false);
  vi.mocked(invoke).mockResolvedValueOnce(["Consolas", "本地字体"]);
  expect(key(",")).toBe(false);
  await flushPromises();
  expect(invoke).toHaveBeenCalledWith("local_fonts");
  await w.get('.appearance [aria-label^="字体，"]').trigger("click");
  await w.get('[aria-label="搜索字体"]').setValue("本地");
  expect(w.get('.appearance [role="option"]').text()).toBe("本地字体");
  await w.get('[aria-label="关闭设置"]').trigger("click");
  expect(w.find(".appearance").exists()).toBe(false);
  vi.mocked(invoke).mockResolvedValueOnce(["Consolas"]);
  await w.get('[aria-label="设置"]').trigger("click");
  await w.get(".appearance .switch").trigger("click");
  expect(w.get('[aria-label="闪烁周期"]').attributes("disabled")).toBeDefined();
  await w.get(".appearance .reset").trigger("click");
  await w.get(".appearance").trigger("cancel");
  expect(w.find(".appearance").exists()).toBe(false);
  w.unmount();
});
it("creates, edits, reopens and deletes a custom palette without changing the preset", async () => {
  const w = mount(App, { attachTo: document.body });
  await flushPromises();
  async function open() {
    vi.mocked(invoke).mockResolvedValueOnce(["Consolas"]);
    await w.get('[aria-label="设置"]').trigger("click");
    await flushPromises();
  }
  await open();
  await w.get(".scheme-row .location").trigger("click");
  await w.get(".scheme-row .add").trigger("click");
  await w.get(".scheme-row .create input").setValue("实验室");
  await w.get(".scheme-row .create button").trigger("click");
  await flushPromises();
  const alert = () => w.get<HTMLInputElement>('[aria-label="告警色值"]');
  await alert().setValue("0066ee");
  await w.get('[aria-label="关闭设置"]').trigger("click");
  await open();
  expect(w.get(".scheme-row .location").text()).toBe("实验室");
  expect(alert().element.value).toBe("#0066EE");
  await w.get(".scheme-row .remove").trigger("click");
  expect(w.get(".scheme-row .remove").text()).toBe("确认删除");
  await w.get(".scheme-row .remove").trigger("click");
  expect(w.get(".scheme-row .location").text()).toBe("亮色");
  expect(alert().element.value).toBe("#FF5555");
  w.unmount();
});
it("bounds the DOM for a large library while reaching offscreen sessions by keyboard and search", async () => {
  const profiles = Array.from({ length: 2000 }, (_, i) => ({
    ...defaults("SSH", 1),
    id: i + 1,
    name: "FW" + (i + 1),
    config: {
      kind: "SSH",
      host: "192.0.2." + i,
      port: 22,
      user: "operator",
      key: null,
    },
  }));
  vi.mocked(invoke).mockResolvedValueOnce({
    folders: [[1, 0, "Sessions"]],
    profiles,
  });
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    expect(w.findAll(".library button").length).toBeLessThan(50);
    await w.get(".library button").trigger("keydown", { key: "End" });
    await flushPromises();
    expect(document.activeElement?.textContent).toContain("FW2000");
    const input = w.get<HTMLInputElement>(".search input");
    input.element.focus();
    await flushPromises();
    expect(w.findAll(".results button").length).toBeLessThan(50);
    await input.trigger("keydown", { key: "ArrowUp" });
    await flushPromises();
    expect(document.activeElement?.textContent).toContain("FW2000");
    input.element.focus();
    await input.setValue("192.0.2.1527");
    expect(w.findAll(".results button")).toHaveLength(1);
    expect(w.get(".results button").text()).toContain("FW1528");
    await input.trigger("keydown", { key: "Enter", isComposing: true });
    expect(w.find(".connect").exists()).toBe(false);
    await input.trigger("keydown", { key: "Enter" });
    expect(w.get<HTMLInputElement>(".connect input").element.value).toBe(
      "192.0.2.1527",
    );
  } finally {
    w.unmount();
  }
});
it("dismisses an empty folder on blur or Enter without creating a record", async () => {
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    const calls = vi.mocked(invoke).mock.calls.length;
    for (const name of ["", "   "]) {
      await w.get('button[aria-label="新建文件夹"]').trigger("click");
      await flushPromises();
      const input = w.get<HTMLInputElement>(".foldername");
      expect(document.activeElement).toBe(input.element);
      await input.setValue(name);
      w.get<HTMLInputElement>(".search input").element.focus();
      await flushPromises();
      expect(w.find(".foldername").exists()).toBe(false);
    }
    await w.get('button[aria-label="新建文件夹"]').trigger("click");
    await w.get(".library form").trigger("submit");
    expect(w.find(".foldername").exists()).toBe(false);
    expect(vi.mocked(invoke).mock.calls.slice(calls)).toEqual([]);
  } finally {
    w.unmount();
  }
});
it("preserves a typed folder on blur but discards it on Escape", async () => {
  const w = mount(App);
  await flushPromises();
  const create = w.get('button[aria-label="新建文件夹"]');
  await create.trigger("click");
  await w.get(".foldername").setValue("实验室");
  await w.get(".foldername").trigger("blur");
  expect(w.get<HTMLInputElement>(".foldername").element.value).toBe("实验室");
  await w.get(".foldername").trigger("keydown", { key: "Escape" });
  expect(w.find(".foldername").exists()).toBe(false);
  await create.trigger("click");
  expect(w.get<HTMLInputElement>(".foldername").element.value).toBe("");
  w.unmount();
});
it("shows new folders in their parent until explicitly opened", async () => {
  const w = mount(App);
  await flushPromises();
  const folders: [number, number, string][] = [];
  for (const [parent, name] of [
    [1, "Servers"],
    [2, "Local"],
  ] as const) {
    await w.get('button[aria-label="新建文件夹"]').trigger("click");
    await w.get(".foldername").setValue(name);
    folders.push([parent + 1, parent, name]);
    vi.mocked(invoke)
      .mockResolvedValueOnce(parent + 1)
      .mockResolvedValueOnce({ folders: [...folders], profiles: [] });
    await w.get(".library form").trigger("submit");
    await flushPromises();
    expect(invoke).toHaveBeenCalledWith("create_folder", { parent, name });
    const child = w.get(".library button:last-of-type");
    expect(child.text()).toBe(name);
    await child.trigger("click");
    expect(child.attributes("aria-expanded")).toBe("true");
    expect(w.get(".library button").text()).toBe("Servers");
  }
  w.unmount();
});
it("expands branches independently without hiding siblings or latching a profile highlight", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({
    folders: [
      [1, 0, "Sessions"],
      [2, 1, "West"],
      [3, 1, "East"],
    ],
    profiles: [1, 2, 3].map((id) => ({
      ...defaults("Terminal", id),
      name: "PC" + id,
      id,
    })),
  });
  const w = mount(App);
  await flushPromises();
  const names = () => w.findAll(".profile span").map((b) => b.text());
  expect(names()).toEqual(["PC1"]);
  const [west, east] = w.findAll(".folder");
  await west.trigger("click");
  await east.trigger("click");
  expect(names()).toEqual(["PC2", "PC3", "PC1"]);
  await w.get(".profile").trigger("click");
  expect(w.find(".selected").exists()).toBe(false);
  await west.trigger("click");
  expect(names()).toEqual(["PC3", "PC1"]);
  w.unmount();
});
it("filters the sidebar by folder without changing the tree or repeating addresses", async () => {
  const profiles = [1, 2, 3].map((id) => ({
    ...defaults("SSH", id),
    name: "FW" + id,
    id,
  }));
  vi.mocked(invoke).mockResolvedValueOnce({
    folders: [
      [1, 0, "Sessions"],
      [2, 1, "Lab"],
      [3, 2, "Switches"],
      [4, 1, "Empty"],
    ],
    profiles,
  });
  const w = mount(App, { attachTo: document.body });
  await flushPromises();
  const names = () => w.findAll(".profile").map((b) => b.text());
  const filter = async (id: number) => {
    await w.get("aside footer .location").trigger("click");
    await w.get('aside footer [data-value="' + id + '"]').trigger("click");
  };
  expect(names()).toEqual(["FW1"]);
  await w.get(".folder").trigger("click");
  expect(names()).toEqual(["FW2", "FW1"]);
  expect(w.get("aside footer .location").text()).toBe("全部会话");
  await filter(2);
  expect(names()).toEqual(["FW2"]);
  expect(w.get(".folder").text()).toBe("Switches");
  await filter(3);
  expect(names()).toEqual(["FW3"]);
  await w.get("section button").trigger("click");
  await w.get(".save input").setValue(true);
  expect(w.get('.connect [aria-label^="保存位置"]').text()).toBe("Switches");
  await w.get(".connect .cancel").trigger("click");
  await filter(4);
  expect(w.get(".library").text()).toContain("还没有保存的会话");
  await filter(1);
  expect(names()).toEqual(["FW2", "FW1"]);
  w.unmount();
});
it("reserves shortcuts for a live desktop and allows deliberate local search", async () => {
  const profile = {
    ...defaults("RDP", 1),
    name: "PC",
    id: 5,
    version: 2,
    hasSecret: true,
  };
  vi.mocked(invoke).mockResolvedValueOnce({
    folders: [[1, 0, "Sessions"]],
    profiles: [profile],
  });
  const w = mount(App, { attachTo: document.body });
  await flushPromises();
  await w.get(".profile").trigger("dblclick");
  await flushPromises();
  expect(w.find(".connect").exists()).toBe(false);
  expect(connect).toHaveBeenLastCalledWith(null);
  for (const key of ["p", ",", "w"]) {
    window.dispatchEvent(
      new KeyboardEvent("keydown", {
        key,
        ctrlKey: true,
        shiftKey: key === "w",
      }),
    );
  }
  await flushPromises();
  expect(w.find(".results,dialog[open]").exists()).toBe(false);
  await w.get(".search input").trigger("focus");
  expect(cover).toHaveBeenLastCalledWith(false, w.get(".results").element);
  await w.get(".search input").trigger("focusout");
  expect(cover).toHaveBeenLastCalledWith(false, null);
  cover.mockClear();
  expect(w.find('nav [aria-label="新建连接"]').exists()).toBe(false);
  await w.get("nav .strip").trigger("contextmenu");
  await flushPromises();
  expect(cover).toHaveBeenLastCalledWith(false, w.get(".menu").element);
  expect(cover.mock.calls.every(([hidden]) => !hidden)).toBe(true);
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "p", ctrlKey: true }),
  );
  await flushPromises();
  expect(cover).toHaveBeenLastCalledWith(false, w.get(".results").element);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
  await flushPromises();
  expect(cover).toHaveBeenLastCalledWith(false, null);
  for (const protocol of ["Telnet", "SSH"]) {
    await w.get("nav .strip").trigger("contextmenu");
    await w
      .findAll(".menu button")
      .find((b) => b.text() === protocol)!
      .trigger("click");
    await flushPromises();
    expect(w.get("dialog.connect[open]").text()).toContain(protocol);
    expect(cover).toHaveBeenLastCalledWith(false, "modal");
    if (protocol === "Telnet") await w.get(".connect .cancel").trigger("click");
  }
  await w.get(".quit").trigger("click");
  expect(w.get("dialog.confirmation[open]").text()).toContain("退出");
  expect(cover).toHaveBeenLastCalledWith(false, "modal");
  await w.get(".confirmation .cancel").trigger("click");
  expect(cover).toHaveBeenLastCalledWith(false, "modal");
  await w.get(".connect .cancel").trigger("click");
  expect(cover).toHaveBeenLastCalledWith(false, null);
  vi.stubGlobal("navigator", {
    clipboard: { writeText: vi.fn().mockResolvedValue(undefined) },
  });
  try {
    await w.get('[aria-label="查看产品版本"]').trigger("click");
    await flushPromises();
    await w.get(".confirmation .primary").trigger("click");
    await flushPromises();
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
      "Beta Release 1.0",
    );
    expect(w.get("article footer [role=status]").text()).toBe("远程桌面");
    expect(w.find(".toast").exists()).toBe(false);
  } finally {
    vi.unstubAllGlobals();
  }
  w.unmount();
});
it("looks up usg0 on each Alt+I and never pastes a stale or missing IP", async () => {
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    await w.get("section button").trigger("click");
    await w.get(".connect form").trigger("submit");
    await flushPromises();
    const host = w.get(".screen");
    paste.mockClear();
    const key = { key: "i", altKey: true };
    vi.mocked(invoke).mockResolvedValueOnce("192.0.2.10");
    await host.trigger("keydown", key);
    await flushPromises();
    expect(invoke).toHaveBeenLastCalledWith("usg0_ipv4");
    expect(paste).toHaveBeenCalledExactlyOnceWith("192.0.2.10");
    await host.trigger("keydown", { ...key, repeat: true });
    vi.mocked(invoke).mockRejectedValueOnce("未找到网络适配器 usg0");
    await host.trigger("keydown", key);
    await flushPromises();
    expect(w.text()).toContain("未找到网络适配器 usg0");
    let resolve!: (text: string) => void;
    vi.mocked(invoke).mockReturnValueOnce(
      new Promise<string>((r) => (resolve = r)),
    );
    await host.trigger("keydown", key);
    w.get<HTMLInputElement>(".search input").element.focus();
    resolve("192.0.2.11");
    await flushPromises();
    expect(paste).toHaveBeenCalledTimes(1);
  } finally {
    w.unmount();
  }
});
it("pastes multiline clipboard data directly through the native reader and rejects a stale focus", async () => {
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    await w.get("section button").trigger("click");
    await w.get(".connect form").trigger("submit");
    await flushPromises();
    const host = w.get(".screen");
    const menuPaste = async () => {
      await host.trigger("contextmenu");
      await w.get(".context button:nth-child(2)").trigger("click");
      await flushPromises();
    };
    paste.mockClear();
    const text = "first\r\n第二行";
    vi.mocked(invoke).mockResolvedValueOnce(text);
    await menuPaste();
    expect(invoke).toHaveBeenLastCalledWith("clipboard_text");
    expect(paste).toHaveBeenCalledExactlyOnceWith(text);
    const e = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", {
      value: { getData: () => text },
    });
    expect(host.element.dispatchEvent(e)).toBe(false);
    await flushPromises();
    expect(paste).toHaveBeenCalledTimes(2);
    vi.mocked(invoke).mockResolvedValueOnce("shortcut");
    await host.trigger("keydown", { key: "v", ctrlKey: true, shiftKey: true });
    await flushPromises();
    expect(paste).toHaveBeenLastCalledWith("shortcut");
    vi.mocked(invoke).mockResolvedValueOnce("native");
    await host.trigger("keydown", { key: "v", ctrlKey: true });
    await flushPromises();
    expect(paste).toHaveBeenLastCalledWith("native");
    expect(w.find("dialog[open]").exists()).toBe(false);
    let resolve!: (text: string) => void;
    vi.mocked(invoke).mockReturnValueOnce(
      new Promise<string>((r) => (resolve = r)),
    );
    await menuPaste();
    w.get<HTMLInputElement>(".search input").element.focus();
    resolve("do not send");
    await flushPromises();
    expect(paste).toHaveBeenCalledTimes(4);
  } finally {
    w.unmount();
  }
});
it("cycles Tab only through fields and submits an open connection with Enter", async () => {
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    await w.findAll("section button")[2].trigger("click");
    const inputs = w.findAll(".connect input:not([type=checkbox])");
    await inputs[0].setValue("demo.example");
    expect(document.activeElement).toBe(w.get(".connect").element);
    await w.get(".connect").trigger("keydown", { key: "Tab" });
    expect(document.activeElement).toBe(inputs[0].element);
    await inputs[0].trigger("keydown", { key: "Tab" });
    expect(document.activeElement).toBe(inputs[1].element);
    await inputs[1].trigger("keydown", { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(inputs[0].element);
    await inputs[0].trigger("keydown", { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(inputs.at(-1)!.element);
    await inputs.at(-1)!.trigger("keydown", { key: "Tab" });
    expect(document.activeElement).toBe(inputs[0].element);
    await inputs[0].trigger("keydown", { key: "Enter" });
    await flushPromises();
    expect(w.find(".connect").exists()).toBe(false);
  } finally {
    w.unmount();
  }
});
it("saves credentials separately from the profile and connects using the stored version", async () => {
  const w = mount(App);
  await flushPromises();
  await w.findAll("section button")[1].trigger("click");
  await w.get(".connect input[data-host]").setValue("local.test");
  await w.get("[data-secret]").setValue("demo-only");
  await w.get(".save input").setValue(true);
  await w.get("input[maxlength]").setValue("Firewall");
  vi.mocked(invoke).mockResolvedValueOnce({
    ...defaults("SSH", 1),
    id: 7,
    version: 1,
    name: "Firewall",
    hasSecret: true,
  });
  await w.get(".connect form").trigger("submit");
  await flushPromises();
  const [cmd, args] = vi.mocked(invoke).mock.calls.at(-1)!;
  expect(cmd).toBe("save_profile");
  expect(args).toMatchObject({
    secret: "demo-only",
    profile: { name: "Firewall" },
  });
  expect(JSON.stringify((args as { profile: unknown }).profile)).not.toContain(
    "demo-only",
  );
  expect(connect).toHaveBeenLastCalledWith(null);
  expect(w.get(".profile span").text()).toBe("Firewall");
  w.unmount();
});
it("retains the sidebar and disables interaction while collapsed", async () => {
  const w = mount(App);
  const sidebar = w.get("aside").element;
  await w.get(".toggle").trigger("click");
  expect(w.get("aside[inert]").element).toBe(sidebar);
  await w.get(".toggle").trigger("click");
  expect(w.get("aside").element).toBe(sidebar);
  expect(w.find("aside[inert]").exists()).toBe(false);
  w.unmount();
});
it("keeps close actions scoped to the dialog, tab and window", async () => {
  const w = mount(App);
  await flushPromises();
  const win = getCurrentWindow();
  expect(w.get(".quit svg path").attributes("d")).toBe("M18 6 6 18");
  await w.get("section button").trigger("click");
  await w.get('.connect [aria-label="关闭"]').trigger("click");
  expect(w.find(".connect").exists()).toBe(false);
  await w.get("section button").trigger("click");
  await w.get("form").trigger("submit");
  await flushPromises();
  await w.get(".quit").trigger("click");
  expect(w.get("dialog[open]").text()).toContain("退出 ShellMind");
  expect(w.get("dialog[open]").text()).not.toContain("shell");
  expect(w.find("dialog[open] p").exists()).toBe(false);
  await w.get(".cancel").trigger("click");
  expect(win.destroy).not.toHaveBeenCalled();
  expect(stop).not.toHaveBeenCalled();
  await w.get('.tab [aria-label="关闭 shell"]').trigger("click");
  expect(w.find("dialog[open]").exists()).toBe(false);
  await flushPromises();
  expect(stop).toHaveBeenCalledWith(true);
  expect(w.find(".tab").exists()).toBe(false);
  expect(w.findAll(".welcome button")).toHaveLength(5);
  await w.get(".quit").trigger("click");
  await flushPromises();
  expect(win.destroy).toHaveBeenCalledOnce();
  w.unmount();
});
it("matches scrollbar-normal.svg and reaches the final line with a minimum thumb", () => {
  expect(slider(140, 60, 80, 24)).toEqual({ top: 24, size: 60, travel: 80 });
  expect(slider(140, 30, 5000, 5000)).toEqual({
    top: 112,
    size: 28,
    travel: 112,
  });
});
it("hides native desktop for an inactive tab and closes it with its attempt", async () => {
  const host = document.createElement("div");
  host.getBoundingClientRect = () =>
    ({ left: 258, top: 78, width: 1182, height: 732 }) as DOMRect;
  const d = desktop(host, 7);
  await d.start(
    2,
    {
      kind: "RDP",
      host: "local",
      port: 3389,
      user: "user",
      resolution: "auto",
      fullscreen: false,
    },
    "",
    vi.fn(),
  );
  expect(invoke).toHaveBeenCalledWith(
    "rdp_open",
    expect.objectContaining({ rect: [258, 78, 1182, 732] }),
  );
  d.cover(true);
  await flushPromises();
  expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
    target: [7, 2],
    rect: [0, 0, 0, 0],
  });
  d.cover(false);
  await flushPromises();
  expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
    target: [7, 2],
    rect: [258, 78, 1182, 732],
  });
  await d.close();
  expect(invoke).toHaveBeenLastCalledWith("rdp_close", { target: [7, 2] });
});
it("rechecks RDP placement after connection without uncovering a hidden tab", async () => {
  vi.useFakeTimers();
  const host = document.createElement("div");
  let top = 78;
  host.getBoundingClientRect = () =>
    ({ left: 0, top, width: 800, height: 600 }) as DOMRect;
  const d = desktop(host, 8);
  const status = vi.fn();
  try {
    await d.start(
      1,
      {
        kind: "RDP",
        host: "local",
        port: 3389,
        user: "user",
        resolution: "auto",
        fullscreen: false,
      },
      "",
      status,
    );
    top = 80;
    vi.mocked(invoke).mockResolvedValueOnce(1);
    await vi.advanceTimersByTimeAsync(400);
    expect(status).toHaveBeenCalledWith(1);
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [8, 1],
      rect: [0, 80, 800, 600],
    });
    d.cover(true);
    vi.mocked(invoke).mockResolvedValueOnce(1);
    await vi.advanceTimersByTimeAsync(400);
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [8, 1],
      rect: [0, 0, 0, 0],
    });
  } finally {
    await d.close();
    vi.useRealTimers();
  }
});

it("has a version dialog and repository action independent of the folder scope", async () => {
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    await w.get('[aria-label="查看产品版本"]').trigger("click");
    await flushPromises();
    expect(w.get("dialog[open] .version").text()).toBe("Beta Release 1.0");
    await w.get(".cancel").trigger("click");
    await w.get("aside footer .location").trigger("click");
    vi.mocked(invoke).mockResolvedValueOnce("D:/test-data");
    await w.get(".manage").trigger("click");
    await flushPromises();
    expect(w.get(".confirmation .target").text()).toBe("D:/test-data");
    const card = w.get(".confirmation");
    expect(document.activeElement).toBe(card.element);
    await card.trigger("keydown", { key: "Enter" });
    expect(invoke).toHaveBeenLastCalledWith("repository_path");
    await card.trigger("keydown", { key: "Tab" });
    expect(document.activeElement).toBe(w.get(".open-repository").element);
    await w
      .get(".open-repository")
      .trigger("keydown", { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(
      w.get(".confirmation .primary").element,
    );
    await w.get(".confirmation .primary").trigger("keydown", { key: "Tab" });
    expect(document.activeElement).toBe(w.get(".open-repository").element);
    await w.get(".open-repository").trigger("click");
    await flushPromises();
    expect(invoke).toHaveBeenLastCalledWith("open_repository");
    vi.mocked(invoke).mockRejectedValueOnce("busy");
    await restoreAppearance();
    await w.get(".confirmation .primary").trigger("click");
    await flushPromises();
    expect(w.get(".confirmation [role=alert]").text()).toContain("读取失败");
    expect(invoke).toHaveBeenLastCalledWith("load_appearance");
    vi.mocked(invoke).mockResolvedValueOnce("{}");
    await restoreAppearance();
    vi.mocked(invoke).mockResolvedValueOnce(null);
    await w.get(".confirmation .primary").trigger("click");
    await flushPromises();
    expect(invoke).toHaveBeenLastCalledWith("relocate_repository");
    expect(w.get(".confirmation .target").text()).toBe("D:/test-data");
    vi.mocked(invoke).mockResolvedValueOnce("D:/new-data");
    await w.get(".confirmation .primary").trigger("click");
    await flushPromises();
    expect(w.find("dialog[open]").exists()).toBe(false);
    expect(w.get(".toast").text()).toContain("已更新");
  } finally {
    w.unmount();
  }
});

it("uses an app folder menu and keeps the root protected", async () => {
  const catalog = {
    folders: [
      [1, 0, "Sessions"],
      [2, 1, "old"],
    ],
    profiles: [],
  };
  vi.mocked(invoke).mockResolvedValueOnce(catalog);
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    const event = new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
    });
    expect(w.get(".window").element.dispatchEvent(event)).toBe(false);
    await w.get(".folder").trigger("contextmenu");
    expect(w.get(".context").text()).toContain("新建子文件夹");
    await w.get(".context button:nth-child(2)").trigger("click");
    await w.get(".confirmation input").setValue("new");
    vi.mocked(invoke)
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce({
        folders: [
          [1, 0, "Sessions"],
          [2, 1, "new"],
        ],
        profiles: [],
      });
    await w.get(".confirmation .primary").trigger("click");
    await flushPromises();
    expect(invoke).toHaveBeenCalledWith("rename_folder", {
      id: 2,
      parent: 1,
      original: "old",
      name: "new",
    });
    expect(w.get(".folder").text()).toBe("new");
    await w.get(".folder").trigger("keydown", { key: "Delete" });
    expect(w.get(".confirmation").text()).toContain("上一级");
    vi.mocked(invoke)
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce({ folders: [[1, 0, "Sessions"]], profiles: [] });
    await w.get(".confirmation .primary").trigger("click");
    await flushPromises();
    expect(invoke).toHaveBeenCalledWith("delete_folder", {
      id: 2,
      parent: 1,
      original: "new",
    });
    expect(w.find(".folder").exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it("keeps a scrollable font list open on dialog focus reset and slides the shared selector by keyboard", async () => {
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    vi.mocked(invoke).mockResolvedValueOnce(
      Array.from({ length: 50 }, (_, i) => "Font " + i),
    );
    await w.get('[aria-label="设置"]').trigger("click");
    await flushPromises();
    expect(w.find(".rail-settings .jump").exists()).toBe(false);
    await w.get('[aria-label^="字体，"]').trigger("click");
    await w.get('[role="listbox"]').trigger("pointerdown");
    await w.get(".appearance").trigger("focusin");
    expect(w.find('[role="listbox"]').exists()).toBe(true);
    await w.get(".heading").trigger("pointerdown");
    expect(w.find('[role="listbox"]').exists()).toBe(false);
    await w.get(".segments button").trigger("keydown", { key: "End" });
    expect(w.get('.segments [aria-pressed="true"]').text()).toBe("下划线");
    expect(
      w.get<HTMLElement>(".segments").element.style.getPropertyValue("--index"),
    ).toBe("2");
    await w.get(".appearance .reset").trigger("click");
  } finally {
    w.unmount();
  }
});
it("starts menus without a selected item, cycles enabled options, and reflects the manual log switch", async () => {
  const w = mount(App, { attachTo: document.body });
  try {
    await flushPromises();
    await w.get("section button").trigger("click");
    await w.get(".connect form").trigger("submit");
    await flushPromises();
    await w.get(".screen").trigger("contextmenu");
    await flushPromises();
    const menu = w.get(".context");
    expect(document.activeElement).toBe(menu.element);
    const enabled = menu.findAll("button:enabled");
    expect(enabled[0].text()).toContain("粘贴");
    expect(enabled.at(-1)!.text()).toContain("开启日志记录");
    await menu.trigger("keydown", { key: "Tab" });
    expect(document.activeElement).toBe(enabled[0].element);
    await enabled[0].trigger("keydown", { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(enabled.at(-1)!.element);
    await enabled.at(-1)!.trigger("keydown", { key: "Tab" });
    expect(document.activeElement).toBe(enabled[0].element);
    await enabled.at(-1)!.trigger("click");
    await w.get(".tab").trigger("contextmenu");
    await flushPromises();
    expect(w.get(".context").text()).toContain("关闭日志记录");
    await w.get(".context button:nth-child(2)").trigger("click");
    await w.get(".screen").trigger("contextmenu");
    await flushPromises();
    expect(w.get(".context").text()).toContain("开启日志记录");
  } finally {
    w.unmount();
  }
});

async function connectedTabs(count: number) {
  stop.mockClear();
  const w = mount(App, { attachTo: document.body });
  await flushPromises();
  for (let i = 0; i < count; i++) {
    await w.get("section button").trigger("click");
    await w.get(".connect form").trigger("submit");
    await flushPromises();
  }
  expect(w.findAll(".tab")).toHaveLength(count);
  return w;
}

it("sends multiline commands silently and keeps pause controls in the status bar", async () => {
  const w = await connectedTabs(1);
  const original = prefs.commands[0];
  try {
    vi.useFakeTimers();
    prefs.commands[0] = { name: "检查", description: "", text: "one\ntwo" };
    await w.vm.$nextTick();
    expect(w.find("[title], nav > button").exists()).toBe(false);
    await w.get(".commands button").trigger("click");
    expect(input).toHaveBeenLastCalledWith("one\r", expect.any(Function));
    expect(w.find(".command-progress, .toast, dialog[open]").exists()).toBe(
      false,
    );
    prompt.mockReturnValue("--More--");
    await vi.advanceTimersByTimeAsync(100);
    expect(w.find(".command-progress, .toast").exists()).toBe(false);
    const resume = w.get(".statusbar .batch button");
    expect(resume.text()).toBe("继续发送");
    prompt.mockReturnValue("");
    await resume.trigger("click");
    await vi.advanceTimersByTimeAsync(0);
    expect(input).toHaveBeenLastCalledWith("two\r", expect.any(Function));
    expect(w.find(".batch, .toast").exists()).toBe(false);
    await w.get(".commands button").trigger("click");
    await w.get('[aria-label="停止发送"]').trigger("click");
    await vi.advanceTimersByTimeAsync(200);
    expect(input).toHaveBeenCalledTimes(3);
  } finally {
    vi.useRealTimers();
    prompt.mockReturnValue("");
    prefs.commands[0] = original;
    w.unmount();
  }
});

it("copies silently and reports clipboard failures", async () => {
  const w = await connectedTabs(0);
  const writeText = vi
    .fn()
    .mockResolvedValueOnce(undefined)
    .mockRejectedValueOnce(new Error());
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  try {
    for (let i = 0; i < 2; i++) {
      await w.get('[aria-label="查看产品版本"]').trigger("click");
      await flushPromises();
      await w.get(".confirmation .primary").trigger("click");
      await flushPromises();
      expect(writeText).toHaveBeenCalledTimes(i + 1);
      if (i === 0) expect(w.find(".toast").exists()).toBe(false);
      else expect(w.get(".toast").text()).toBe("剪贴板不可用");
    }
  } finally {
    vi.unstubAllGlobals();
    w.unmount();
  }
});

it("opens each form from the start page and retains the new connection shortcut", async () => {
  const w = await connectedTabs(0);
  try {
    const list = w.get(".welcome");
    expect(list.get("h1").text()).toBe("新建会话");
    expect(list.find(".open-saved").exists()).toBe(false);
    const rows = list.findAll("button");
    const icons = rows.map((row) => row.get("svg").html());
    expect(icons).toEqual(
      w.findAll("aside section button svg").map((svg) => svg.html()),
    );
    expect(list.findAll("svg")).toHaveLength(5);
    expect(rows.map((b) => b.text())).toEqual([
      "本地终端",
      "SSH 连接",
      "Telnet 连接",
      "RDP 远程桌面",
      "串口连接",
    ]);
    expect(list.find("kbd, [title], [aria-keyshortcuts]").exists()).toBe(false);
    rows[0].element.focus();
    await rows[0].trigger("keydown", { key: "ArrowUp" });
    expect(document.activeElement).toBe(rows[4].element);
    for (const [i, label] of [
      "本地终端",
      "SSH",
      "Telnet",
      "RDP",
      "Serial",
    ].entries()) {
      await rows[i].trigger("click");
      await flushPromises();
      expect(w.get("dialog.connect[open] h2").text()).toContain(label);
      expect(w.find(".context").exists()).toBe(false);
      await w.get(".connect .cancel").trigger("click");
    }
    window.dispatchEvent(
      new KeyboardEvent("keydown", { key: "n", ctrlKey: true, shiftKey: true }),
    );
    await flushPromises();
    expect(w.findAll(".context button")).toHaveLength(5);
    expect(w.find(".connect").exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it("keeps custom bindings active without hints on the start page and opens saved sessions", async () => {
  const previous = prefs.bindings;
  vi.mocked(invoke).mockResolvedValueOnce({
    folders: [[1, 0, "Sessions"]],
    profiles: [{ ...defaults("SSH", 1), id: 7, name: "Router" }],
  });
  const w = await connectedTabs(0);
  try {
    prefs.bindings = {
      ...previous,
      Terminal: "",
      SSH: "Ctrl+Alt+S",
      find: "Ctrl+K",
    };
    await flushPromises();
    const list = w.get(".welcome");
    expect(list.find("kbd, [title], [aria-keyshortcuts]").exists()).toBe(false);
    expect(list.text()).not.toContain("Ctrl");
    await list.trigger("keydown", { key: "s", ctrlKey: true, altKey: true });
    await flushPromises();
    expect(w.get(".connect h2").text()).toContain("SSH");
    await w.get(".connect .cancel").trigger("click");
    const saved = w.get(".welcome .open-saved");
    expect(saved.findAll("svg")).toHaveLength(1);
    expect(saved.text()).toBe("已保存的会话");
    await saved.trigger("click");
    await flushPromises();
    expect(document.activeElement).toBe(w.get(".search input").element);
    expect(w.get(".results").text()).toContain("Router");
  } finally {
    prefs.bindings = previous;
    w.unmount();
  }
});

it("accepts a single plain Enter on the exit confirmation and cleans up every session", async () => {
  const w = await connectedTabs(2);
  const win = getCurrentWindow();
  vi.mocked(win.destroy).mockClear();
  try {
    await w.get(".quit").trigger("click");
    const card = w.get("dialog.confirmation[open]");
    expect(document.activeElement).toBe(card.element);
    for (const opt of [
      { repeat: true },
      { isComposing: true },
      { ctrlKey: true },
      { shiftKey: true },
    ])
      await card.trigger("keydown", { key: "Enter", ...opt });
    await card.get(".cancel").trigger("keydown", { key: "Enter" });
    expect(stop).not.toHaveBeenCalled();
    expect(win.destroy).not.toHaveBeenCalled();
    await card.trigger("keydown", { key: "Enter" });
    await flushPromises();
    expect(stop).toHaveBeenCalledTimes(2);
    expect(stop).toHaveBeenCalledWith(false);
    expect(win.destroy).toHaveBeenCalledOnce();
  } finally {
    w.unmount();
  }
});

it.each(["关闭标签", "关闭其他标签", "关闭右侧标签"])(
  "closes the requested tabs directly from %s",
  async (action) => {
    const w = await connectedTabs(3);
    try {
      const tabs = w.findAll(".tab");
      await tabs[1].trigger("contextmenu");
      await w
        .findAll(".context button")
        .find((b) => b.text().startsWith(action))!
        .trigger("click");
      await flushPromises();
      expect(w.find("dialog[open]").exists()).toBe(false);
      const keep =
        action === "关闭标签"
          ? [0, 2]
          : action === "关闭其他标签"
            ? [1]
            : [0, 1];
      expect(stop).toHaveBeenCalledTimes(3 - keep.length);
      expect(w.findAll(".tab").map((t) => t.element)).toEqual(
        keep.map((i) => tabs[i].element),
      );
      expect(w.get(".tab.active").element).toBe(tabs[keep.at(-1)!].element);
    } finally {
      w.unmount();
    }
  },
);

it("shares pending cleanup for middle click and the close shortcut", async () => {
  const w = await connectedTabs(1);
  try {
    let finish!: () => void;
    stop.mockReturnValueOnce(
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
    );
    await w
      .get(".screen")
      .trigger("keydown", { key: "w", ctrlKey: true, shiftKey: true });
    expect(stop).toHaveBeenCalledOnce();
    w.get(".tab").element.dispatchEvent(
      new MouseEvent("auxclick", { button: 1, bubbles: true }),
    );
    expect(stop).toHaveBeenCalledOnce();
    expect(w.find("dialog[open]").exists()).toBe(false);
    finish();
    await flushPromises();
    expect(w.find(".tab").exists()).toBe(false);
  } finally {
    w.unmount();
  }
});

it("keeps a tab available for retry when cleanup fails", async () => {
  const w = await connectedTabs(1);
  try {
    stop.mockRejectedValueOnce("stop failed");
    w.get(".tab").element.dispatchEvent(
      new MouseEvent("auxclick", { button: 1, bubbles: true }),
    );
    await flushPromises();
    expect(w.get(".tab").exists()).toBe(true);
    expect(w.text()).toContain("stop failed");
    await w.get('.tab [aria-label="关闭 shell"]').trigger("click");
    await flushPromises();
    expect(w.find(".tab").exists()).toBe(false);
  } finally {
    w.unmount();
  }
});
