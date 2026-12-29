// @vitest-environment jsdom
import { it, expect, vi, beforeAll } from "vitest";
import { mount, flushPromises } from "@vue/test-utils";
import App from "../src/App.vue";
import { slider } from "../src/scrollbar";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "../src/rdp";
import { defaults } from "../src/connections";

vi.mock("@tauri-apps/api/window", () => {
  const win = {
    onCloseRequested: vi.fn(),
    destroy: vi.fn().mockResolvedValue(undefined),
  };
  return { getCurrentWindow: () => win };
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue({ folders: [], profiles: [] }),
}));
const stop = vi.fn().mockResolvedValue(undefined);
const cover = vi.fn(),
  connect = vi.fn();
vi.mock("../src/terminal", () => ({
  session: (profile: unknown) => ({
    profile,
    id: 1,
    label: "shell",
    host: document.createElement("div"),
    rdp: { cover },
    state: { status: "已连接" },
    focus: vi.fn(),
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
it("shows new folders in their parent until explicitly opened", async () => {
  const w = mount(App);
  await flushPromises();
  const folders: [number, number, string][] = [];
  for (const [parent, name] of [
    [1, "Servers"],
    [2, "Local"],
  ] as const) {
    await w.get('[title="新建文件夹"]').trigger("click");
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
it("reopens a protected RDP session and keeps its desktop visible during Ctrl+P", async () => {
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
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "p", ctrlKey: true }),
  );
  await flushPromises();
  expect(cover).toHaveBeenLastCalledWith(false, w.get(".results").element);
  await w.get(".search input").trigger("focusout");
  expect(cover).toHaveBeenLastCalledWith(false, null);
  w.unmount();
});
it("saves credentials separately from the profile and connects using the stored version", async () => {
  const w = mount(App);
  await flushPromises();
  await w.findAll("section button")[1].trigger("click");
  await w.get(".connect input[autofocus]").setValue("local.test");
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
  await w.get('.connect [title="关闭"]').trigger("click");
  expect(w.find(".connect").exists()).toBe(false);
  await w.get("section button").trigger("click");
  await w.get("form").trigger("submit");
  await flushPromises();
  await w.get(".quit").trigger("click");
  expect(w.get("dialog[open]").text()).toContain("退出 ShellMind");
  await w.get(".cancel").trigger("click");
  expect(win.destroy).not.toHaveBeenCalled();
  expect(stop).not.toHaveBeenCalled();
  await w.get('[title="关闭标签"]').trigger("click");
  await w.get("dialog[open] .primary").trigger("click");
  await flushPromises();
  expect(stop).toHaveBeenCalledWith(true);
  expect(w.find(".tab").exists()).toBe(false);
  await w.get(".quit").trigger("click");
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
it("hides native desktop during dialogs and closes it with its attempt", async () => {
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
  expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
    target: [7, 2],
    rect: [0, 0, 0, 0],
  });
  d.cover(false);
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
