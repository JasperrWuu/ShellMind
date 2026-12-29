// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "../src/rdp";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue(1),
}));

const config = {
  kind: "RDP",
  host: "local",
  port: 3389,
  user: "user",
  resolution: "auto",
  fullscreen: false,
} as const;

it("serializes resize bursts with polling, skips hidden layout and stops after disconnect", async () => {
  vi.useFakeTimers();
  vi.mocked(invoke).mockClear();
  const host = document.createElement("div");
  const measure = vi.fn(() => new DOMRect(0, 0, 800, 600));
  host.getBoundingClientRect = measure;
  const rdp = desktop(host, 8),
    status = vi.fn();
  try {
    await rdp.start(1, config, null, status);
    expect(invoke).toHaveBeenCalledTimes(1);
    let finish!: (value: number) => void;
    vi.mocked(invoke).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    await vi.advanceTimersByTimeAsync(400);
    for (let size = 801; size <= 900; size++) {
      measure.mockReturnValue(new DOMRect(0, 0, size, 600));
      rdp.update();
    }
    rdp.cover(true);
    expect(invoke).toHaveBeenCalledTimes(2);
    measure.mockClear();
    finish(1);
    await vi.advanceTimersByTimeAsync(4000);
    expect(measure).not.toHaveBeenCalled();
    // Open, initial poll, hide once and two background polls.
    expect(invoke).toHaveBeenCalledTimes(5);
    expect(status).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [8, 1],
      rect: [0, 0, 0, 0],
    });
    rdp.cover(false);
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [8, 1],
      rect: [0, 0, 900, 600],
    });
    vi.mocked(invoke).mockResolvedValueOnce(0);
    await vi.advanceTimersByTimeAsync(400);
    expect(invoke).toHaveBeenLastCalledWith("rdp_close", { target: [8, 1] });
    expect(status).toHaveBeenLastCalledWith(0, "");
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    await rdp.close();
    vi.useRealTimers();
  }
});

it("keeps the RDP pane at full size and only excludes the search results", async () => {
  let resize!: () => void;
  const disconnect = vi.fn();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        resize = callback;
      }
      observe = vi.fn();
      disconnect = disconnect;
    },
  );
  vi.stubGlobal("devicePixelRatio", 1.5);
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(258, 78, 800, 600);
  const results = document.createElement("div");
  results.style.borderBottomLeftRadius = "9px";
  results.getBoundingClientRect = () => new DOMRect(300, 42, 460, 160);
  const rdp = desktop(host, 9);
  const rect = [387, 117, 1200, 900];
  const target = [9, 1];
  const saved = { id: 52, version: 3 };
  try {
    await rdp.start(1, config, null, vi.fn(), saved);
    expect(invoke).toHaveBeenCalledWith(
      "rdp_open",
      expect.objectContaining({ target, rect, secret: null, saved }),
    );
    rdp.cover(false, results);
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target,
      rect,
      clip: [63, -54, 753, 186, 14],
    });
    results.getBoundingClientRect = () => new DOMRect(300, 42, 460, 90);
    resize();
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target,
      rect,
      clip: [63, -54, 753, 81, 14],
    });
    vi.stubGlobal("devicePixelRatio", 1);
    const add = document.createElement("div");
    add.style.borderBottomLeftRadius = "9px";
    add.getBoundingClientRect = () => new DOMRect(842, 84, 210, 174);
    rdp.cover(false, add);
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target,
      rect: [258, 78, 800, 600],
      clip: [584, 6, 794, 180, 9],
    });
    vi.stubGlobal("devicePixelRatio", 1.5);
    rdp.cover(false);
    await Promise.resolve();
    expect(disconnect).toHaveBeenCalled();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", { target, rect });
  } finally {
    await rdp.close();
    vi.unstubAllGlobals();
  }
});

it("keeps a dialog and its outlying dropdown visible over a disabled live RDP surface", async () => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
  vi.stubGlobal("devicePixelRatio", 1.25);
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(258, 78, 801.2, 600);
  const dialog = document.createElement("dialog");
  dialog.getBoundingClientRect = () => new DOMRect(300, 120, 480, 400);
  const popup = document.createElement("div");
  popup.className = "locations";
  popup.getBoundingClientRect = () => new DOMRect(530, 410, 240, 200);
  const rdp = desktop(host, 10);
  try {
    await rdp.start(1, config, null, vi.fn());
    expect(invoke).toHaveBeenLastCalledWith(
      "rdp_open",
      expect.objectContaining({
        rect: [323, 98, 1001, 750],
        size: [1001, 750],
      }),
    );
    rdp.cover(false, dialog);
    await Promise.resolve();
    dialog.append(popup);
    await Promise.resolve();
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [10, 1],
      rect: [323, 98, 1001, 750],
      clip: [52, 52, 652, 552, 0],
      popup: [339, 414, 640, 665, 0],
      modal: true,
    });
    rdp.cover(false);
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [10, 1],
      rect: [323, 98, 1001, 750],
    });
  } finally {
    await rdp.close();
    vi.unstubAllGlobals();
  }
});
