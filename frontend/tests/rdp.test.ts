// @vitest-environment jsdom
import { expect, it, onTestFinished, vi } from "vitest";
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

it("shows one frame beneath the entire modal stack and restores live RDP at the latest size", async () => {
  vi.useFakeTimers();
  const putImageData = vi.fn();
  const context = vi
    .spyOn(HTMLCanvasElement.prototype, "getContext")
    .mockReturnValue({ putImageData } as unknown as CanvasRenderingContext2D);
  vi.stubGlobal(
    "ImageData",
    class {
      constructor(
        public data: Uint8ClampedArray,
        public width: number,
        public height: number,
      ) {}
    },
  );
  vi.stubGlobal("devicePixelRatio", 1.25);
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(258, 78, 801.2, 600);
  const rdp = desktop(host, 10);
  const status = vi.fn();
  try {
    await rdp.start(1, config, null, status);
    expect(invoke).toHaveBeenLastCalledWith(
      "rdp_open",
      expect.objectContaining({
        rect: [323, 98, 1001, 750],
        size: [1001, 750],
      }),
    );
    const frame = new ArrayBuffer(20);
    new Int32Array(frame, 0, 3).set([1, 2, 1]);
    const pixels = new Uint8ClampedArray(frame, 12);
    pixels.set([32, 60, 90, 255, 10, 30, 50, 255]);
    vi.mocked(invoke).mockResolvedValueOnce(frame);
    rdp.cover(false, "modal");
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [10, 1],
      rect: [0, 0, 0, 0],
      modal: true,
    });
    expect(putImageData).toHaveBeenCalledWith(
      { data: pixels, width: 2, height: 1 },
      0,
      0,
    );
    const canvas = host.querySelector("canvas");
    expect(canvas).toBeTruthy();
    await vi.advanceTimersToNextFrame();
    expect(invoke).toHaveBeenLastCalledWith(
      "rdp_view",
      expect.objectContaining({ modal: true }),
    );
    await vi.advanceTimersToNextFrame();
    await Promise.resolve();
    expect(status).toHaveBeenCalledWith(1);
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [10, 1],
      rect: [0, 0, 0, 0],
    });
    host.getBoundingClientRect = () => new DOMRect(258, 78, 900, 600);
    rdp.cover(false, "modal");
    await vi.advanceTimersByTimeAsync(800);
    expect(host.querySelector("canvas")).toBe(canvas);
    expect(putImageData).toHaveBeenCalledOnce();
    rdp.cover(false);
    await Promise.resolve();
    expect(host.querySelector("canvas")).toBeNull();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [10, 1],
      rect: [323, 98, 1125, 750],
    });
  } finally {
    await rdp.close();
    context.mockRestore();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  }
});

it("ignores a late preview after the dialog closes and keeps polling the live control", async () => {
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(0, 78, 800, 600);
  const rdp = desktop(host, 11);
  const context = vi.spyOn(HTMLCanvasElement.prototype, "getContext");
  try {
    await rdp.start(1, config, null, vi.fn());
    let finish!: (frame: ArrayBuffer) => void;
    vi.mocked(invoke).mockReturnValueOnce(
      new Promise<ArrayBuffer>((resolve) => {
        finish = resolve;
      }),
    );
    rdp.cover(false, "modal");
    rdp.cover(false);
    finish(new Int32Array([1, 1, 1, -1]).buffer);
    await Promise.resolve();
    expect(context).not.toHaveBeenCalled();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [11, 1],
      rect: [0, 78, 800, 600],
    });
  } finally {
    context.mockRestore();
    await rdp.close();
  }
});
it("restores keyboard focus only on an explicit request for a visible, uncovered desktop", async () => {
  vi.mocked(invoke).mockClear();
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(0, 78, 800, 600);
  const d = desktop(host, 14);
  try {
    await d.start(1, config, null, vi.fn());
    d.focus();
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [14, 1],
      rect: [0, 78, 800, 600],
      focus: true,
    });
    d.cover(true);
    await Promise.resolve();
    d.focus();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [14, 1],
      rect: [0, 0, 0, 0],
    });
    d.cover(false);
    await Promise.resolve();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target: [14, 1],
      rect: [0, 78, 800, 600],
    });
  } finally {
    await d.close();
  }
});

const missedFocus = { state: 1, focused: false };
async function focusFixture() {
  vi.useFakeTimers();
  vi.mocked(invoke).mockClear();
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(0, 78, 800, 600);
  const d = desktop(host, 16);
  const status = vi.fn();
  onTestFinished(async () => {
    await d.close();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });
  await d.start(1, config, null, status);
  const requests = () =>
    vi
      .mocked(invoke)
      .mock.calls.filter(
        ([cmd, args]) =>
          cmd === "rdp_view" && args && "focus" in args && args.focus,
      );
  return { d, status, requests, host };
}

it("retries one confirmed miss, never a successful focus or a steady poll", async () => {
  const { d, status, requests } = await focusFixture();
  vi.mocked(invoke).mockResolvedValueOnce({ state: 1, focused: true });
  d.focus();
  await vi.advanceTimersByTimeAsync(2000);
  expect(requests()).toHaveLength(1);
  vi.mocked(invoke)
    .mockResolvedValueOnce(missedFocus)
    .mockResolvedValueOnce(missedFocus);
  d.focus();
  await vi.advanceTimersByTimeAsync(79);
  expect(requests()).toHaveLength(2);
  await vi.advanceTimersByTimeAsync(1);
  expect(requests()).toHaveLength(3);
  await vi.advanceTimersByTimeAsync(2000);
  expect(requests()).toHaveLength(3);
  expect(status).toHaveBeenCalledExactlyOnceWith(1);
});

it.each(["blur", "focusin", "pointerdown", "keydown", "visibilitychange"])(
  "cancels the pending focus retry on %s",
  async (event) => {
    const { d, requests } = await focusFixture();
    vi.mocked(invoke).mockResolvedValueOnce(missedFocus);
    d.focus();
    await Promise.resolve();
    const receiver = event === "blur" ? window : document;
    receiver.dispatchEvent(new Event(event));
    await vi.advanceTimersByTimeAsync(800);
    expect(requests()).toHaveLength(1);
  },
);

it.each(["tab", "menu", "modal", "zero size", "reconnect"])(
  "does not carry a focus retry across %s changes",
  async (change) => {
    const { d, requests, host } = await focusFixture();
    vi.mocked(invoke).mockResolvedValueOnce(missedFocus);
    d.focus();
    await Promise.resolve();
    if (change === "tab") d.cover(true);
    if (change === "menu") {
      vi.stubGlobal(
        "ResizeObserver",
        class {
          observe = vi.fn();
          disconnect = vi.fn();
        },
      );
      d.cover(false, document.createElement("div"));
    }
    if (change === "modal") d.cover(false, "modal");
    if (change === "zero size")
      host.getBoundingClientRect = () => new DOMRect();
    if (change === "reconnect") {
      await d.close();
      expect(vi.getTimerCount()).toBe(0);
      await d.start(2, config, null, vi.fn());
    }
    await vi.advanceTimersByTimeAsync(10);
    d.cover(false);
    await vi.advanceTimersByTimeAsync(800);
    expect(requests()).toHaveLength(1);
  },
);

it("ignores a late focus failure after expiry or a newer request", async () => {
  const { d, requests } = await focusFixture();
  for (const replace of [false, true]) {
    let finish!: () => void;
    vi.mocked(invoke).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = () => resolve(missedFocus);
      }),
    );
    d.focus();
    if (replace) d.focus();
    else await vi.advanceTimersByTimeAsync(350);
    finish();
    await vi.advanceTimersByTimeAsync(800);
    expect(requests()).toHaveLength(replace ? 3 : 1);
  }
});

it("cancels a pending modal paint when dismissed before the second frame", async () => {
  vi.useFakeTimers();
  vi.mocked(invoke).mockClear();
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(0, 78, 800, 600);
  const d = desktop(host, 15);
  try {
    await d.start(1, config, null, vi.fn());
    d.cover(false, "modal");
    await Promise.resolve();
    await vi.advanceTimersToNextFrame();
    d.focus();
    d.cover(false);
    await vi.advanceTimersByTimeAsync(70);
    const calls = vi
      .mocked(invoke)
      .mock.calls.filter(([cmd]) => cmd === "rdp_view");
    expect(calls).toEqual([
      ["rdp_view", { target: [15, 1], rect: [0, 0, 0, 0], modal: true }],
      ["rdp_view", { target: [15, 1], rect: [0, 78, 800, 600] }],
    ]);
  } finally {
    await d.close();
    vi.useRealTimers();
  }
});

it("shares close and retries the same native target after rejected dispatch", async () => {
  const r = desktop(document.createElement("div"), 11);
  const ipc = vi.mocked(invoke);
  ipc.mockClear().mockResolvedValue(1);
  await r.start(1, config, null, vi.fn());
  ipc.mockRejectedValueOnce("busy");
  await expect(r.close()).rejects.toBe("busy");
  await Promise.all([r.close(), r.close()]);
  expect(ipc.mock.calls.filter(([c]) => c === "rdp_close")).toEqual(
    Array(2).fill(["rdp_close", { target: [11, 1] }]),
  );
});
