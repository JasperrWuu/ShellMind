// @vitest-environment jsdom
import { beforeEach, afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "../src/rdp";

vi.mock("@tauri-apps/api/core", () => ({ Channel: class {}, invoke: vi.fn() }));
const ipc = vi.mocked(invoke);
const config = {
  port: 3389,
  fullscreen: false,
  systemKeys: "remote",
  resolution: "auto",
  clipboard: false,
  kind: "RDP",
  host: "local",
  user: "user",
} as const;
const rect = [0, 78, 800, 600];
const target = [7, 1];
let host: HTMLDivElement;
let d: ReturnType<typeof desktop>;
let status = vi.fn();
function channel() {
  return (
    ipc.mock.calls.find(([cmd]) => cmd === "rdp_open")![1] as {
      channel: { onmessage: (event: unknown) => void };
    }
  ).channel;
}
function emit(phase: string, generation = 1, detail = "", extra = {}) {
  channel().onmessage({ target, generation, phase, detail, ...extra });
}
beforeEach(() => {
  vi.useFakeTimers();
  ipc.mockReset().mockResolvedValue(undefined);
  status = vi.fn();
  host = document.createElement("div");
  host.getBoundingClientRect = vi.fn(() => new DOMRect(...rect));
  d = desktop(host, 7);
});
afterEach(async () => {
  await d.close();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
it("rounds physical edges at fractional DPI and passes a saved login by reference", async () => {
  vi.stubGlobal("devicePixelRatio", 1.25);
  host.getBoundingClientRect = () => new DOMRect(258, 78, 801.2, 600);
  const saved = { id: 52, version: 3 };
  await d.start(1, config, null, status, saved);
  expect(ipc).toHaveBeenCalledWith(
    "rdp_open",
    expect.objectContaining({
      target,
      saved,
      secret: null,
      rect: [323, 98, 1001, 750],
      size: [1001, 750],
    }),
  );
  await vi.advanceTimersByTimeAsync(5000);
  expect(ipc).toHaveBeenCalledTimes(1);
});
it("waits for a first frame without stealing focus, drops old generations and stale targets", async () => {
  await d.start(1, config, null, status);
  emit("auth", 1, "正在验证");
  expect(status).toHaveBeenLastCalledWith(2);
  emit("ready");
  expect(status).toHaveBeenLastCalledWith(1);
  emit("retry", 2, "重连");
  emit("failed", 1, "旧连接");
  emit("ready", 2, "", { target: [7, 0] });
  expect(d.info.phase).toBe("重连");
  expect(status).toHaveBeenCalledTimes(3);
  emit("ready", 2);
  expect(ipc).toHaveBeenCalledTimes(1);
  await d.action("sas");
  expect(ipc).toHaveBeenLastCalledWith(
    "rdp_action",
    expect.objectContaining({ target, action: "sas", generation: 2 }),
  );
});
it("invalidates open immediately and shares repeated close operations", async () => {
  let finish!: () => void;
  ipc.mockReturnValueOnce(
    new Promise<void>((resolve) => {
      finish = resolve;
    }),
  );
  const opening = d.start(1, config, null, status);
  const closing = d.close();
  expect(d.close()).toBe(closing);
  finish();
  await Promise.all([opening, closing]);
  emit("ready");
  await vi.advanceTimersByTimeAsync(2000);
  expect(status).not.toHaveBeenCalled();
  expect(ipc).toHaveBeenCalledTimes(2);
  expect(ipc).toHaveBeenLastCalledWith("rdp_close", { target });
  expect(vi.getTimerCount()).toBe(0);
});
it("coalesces resize bursts while IPC is busy and never measures hidden tabs", async () => {
  await d.start(1, config, null, status);
  let finish!: () => void;
  ipc.mockReturnValueOnce(
    new Promise<void>((resolve) => {
      finish = resolve;
    }),
  );
  for (let width = 801; width <= 900; width++) {
    vi.mocked(host.getBoundingClientRect).mockReturnValue(
      new DOMRect(0, 78, width, 600),
    );
    d.update();
  }
  d.cover(true);
  expect(ipc).toHaveBeenCalledTimes(2);
  vi.mocked(host.getBoundingClientRect).mockClear();
  finish();
  await vi.advanceTimersByTimeAsync(6000);
  expect(host.getBoundingClientRect).not.toHaveBeenCalled();
  expect(ipc).toHaveBeenCalledTimes(3);
  expect(ipc).toHaveBeenLastCalledWith(
    "rdp_view",
    expect.objectContaining({ target, rect: [0, 0, 0, 0], blocked: true }),
  );
  d.cover(false);
  expect(ipc).toHaveBeenLastCalledWith("rdp_view", {
    target,
    rect: [0, 78, 900, 600],
    blocked: false,
    fullscreen: false,
  });
});
it("blocks input behind local overlays and restores without fetching a frame or refocusing", async () => {
  await d.start(1, config, null, status);
  d.cover(false, document.createElement("div"));
  await Promise.resolve();
  d.cover(false, "modal");
  await Promise.resolve();
  expect(ipc).toHaveBeenLastCalledWith("rdp_view", {
    target,
    rect: [0, 0, 0, 0],
    blocked: true,
    fullscreen: false,
  });
  expect(host.querySelector("canvas")).toBeNull();
  d.cover(false);
  expect(ipc).toHaveBeenLastCalledWith("rdp_view", {
    target,
    rect,
    blocked: false,
    fullscreen: false,
  });
});
it("keeps the desktop visible around a menu at fractional DPI and dismisses locally", async () => {
  vi.stubGlobal("devicePixelRatio", 1.5);
  host.getBoundingClientRect = () => new DOMRect(258, 78, 800, 600);
  const menu = document.createElement("div");
  menu.style.borderBottomLeftRadius = "9px";
  menu.getBoundingClientRect = () => new DOMRect(300, 42, 460, 160);
  const dismiss = vi.fn();
  host.addEventListener("rdp-dismiss", dismiss);
  await d.start(1, config, null, status);
  d.cover(false, menu);
  await Promise.resolve();
  expect(ipc).toHaveBeenLastCalledWith("rdp_view", {
    target,
    rect: [387, 117, 1200, 900],
    blocked: false,
    fullscreen: false,
    clip: [63, -54, 753, 186, 14],
  });
  emit("dismiss");
  expect(dismiss).toHaveBeenCalledOnce();
  expect(status).not.toHaveBeenCalled();
});
it("binds explicit certificate decisions to the reported fingerprint and generation", async () => {
  await d.start(1, config, null, status);
  emit("certificate", 2, "证书不受信任", { fingerprint: "AB" });
  expect(status).toHaveBeenLastCalledWith(2, "证书不受信任", "AB");
  await d.action("trust", "AB");
  expect(ipc).toHaveBeenLastCalledWith("rdp_action", {
    target,
    generation: 2,
    action: "trust",
    fingerprint: "AB",
  });
  emit("failed", 2, "验证失败");
  await vi.advanceTimersByTimeAsync(0);
  expect(status).toHaveBeenLastCalledWith(0, "验证失败");
  expect(vi.getTimerCount()).toBe(0);
});
it("ignores a previous channel after a manual reconnect", async () => {
  await d.start(1, config, null, status);
  const old = channel();
  await d.close();
  await d.start(2, config, null, status);
  old.onmessage({ target, generation: 9, phase: "closed" });
  expect(status).not.toHaveBeenCalled();
  expect(ipc).toHaveBeenLastCalledWith(
    "rdp_open",
    expect.objectContaining({ target: [7, 2] }),
  );
});
