// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { nextTick } from "vue";
import { prefs, scheme } from "../src/appearance";
import { session } from "../src/terminal";
import { defaults } from "../src/connections";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue(undefined),
  Channel: class {},
}));
vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    proposeDimensions() {
      return { cols: 1200, rows: 620 };
    }
  },
}));
vi.mock("../src/scrollbar", () => ({ scrollbar: () => () => {} }));

// Keep write callbacks separate from the parser batch boundary, just as xterm does.
const write = vi.fn<(bytes: Uint8Array, done: () => void) => void>();
const paste = vi.fn<(text: string) => void>();
let options: { theme: Record<string, string> };
let bracketed = false;
let parsed: () => void;
vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    get options() {
      return options;
    }
    set options(value: typeof options) {
      options = value;
    }
    write = write;
    deliver!: (data: string) => void;
    paste(text: string) {
      paste(text);
      const value = text.replace(/\r?\n/g, "\r");
      this.deliver(bracketed ? "\x1b[200~" + value + "\x1b[201~" : value);
    }
    onWriteParsed(fn: () => void) {
      parsed = fn;
    }
    onData(callback: (data: string) => void) {
      this.deliver = callback;
    }
    onBinary() {}
    attachCustomKeyEventHandler() {}
    loadAddon() {}
    open() {}
    focus() {}
    dispose() {}
    resize(cols: number, rows: number) {
      Object.assign(this, { cols, rows });
    }
  },
}));
beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
});
afterEach(() => vi.unstubAllGlobals());
type OpenMessage = { channel: { onmessage: (message: unknown) => void } };
function frame(seq: number) {
  const bytes = new Uint8Array([0, 0, 0, 0, 0x00, 0x1b, 0xff]);
  new DataView(bytes.buffer).setUint32(0, seq, true);
  return bytes.buffer;
}
function opened() {
  const t = session(defaults("Terminal", 1));
  Object.defineProperties(t.host, {
    clientWidth: { value: 7200 },
    clientHeight: { value: 6000 },
  });
  t.connect();
  const open = vi.mocked(invoke).mock.calls[0][1] as OpenMessage;
  return { t, deliver: open.channel.onmessage };
}
it("passes a raw payload view through and cumulatively acknowledges only parsed bytes", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  expect(t.state).toMatchObject({ cols: 1000, rows: 500 });
  const first = frame(0x1234);
  deliver(first);
  deliver(frame(0x1235));
  deliver(frame(0x1236));
  expect(write.mock.calls[0][0].buffer).toBe(first);
  expect(Array.from(write.mock.calls[0][0])).toEqual([0, 0x1b, 0xff]);
  const acks = () =>
    vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "ack");
  write.mock.calls[0][1]();
  write.mock.calls[1][1]();
  expect(acks()).toHaveLength(0);
  parsed();
  expect(acks()).toEqual([
    ["ack", { target: { session: t.id, attempt: 1 }, seq: 0x1235 }],
  ]);
  write.mock.calls[2][1]();
  parsed();
  expect(acks()).toHaveLength(2);
  await t.stop(true);
});
it("distinguishes interrupted sessions from failures before the next attempt is ready", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  deliver({ type: "end", error: "network interrupted" });
  expect(t.state).toMatchObject({
    status: "已断开",
    error: "network interrupted",
  });
  t.connect();
  const retry = vi.mocked(invoke).mock.lastCall![1] as OpenMessage;
  retry.channel.onmessage({ type: "end", error: "unavailable" });
  expect(t.state).toMatchObject({ status: "连接失败", error: "unavailable" });
  await t.stop(true);
});
it("rejects duplicate connects and late data from a disconnected attempt", async () => {
  const { t, deliver } = opened();
  t.connect();
  expect(invoke).toHaveBeenCalledTimes(1);
  deliver({ type: "ready" });
  deliver(frame(1));
  await t.stop(false);
  deliver({ type: "end", error: "late end" });
  expect(t.state.status).toBe("已断开");
  t.connect();
  deliver(frame(2));
  write.mock.calls[0][1]();
  parsed();
  expect(write).toHaveBeenCalledTimes(1);
  expect(invoke).not.toHaveBeenCalledWith("ack", expect.anything());
  await t.stop(true);
});
it("ignores late ready frames while cancellation waits for open to return", async () => {
  const { t, deliver } = opened();
  const stopping = t.stop(true);
  deliver({ type: "ready" });
  deliver(frame(1));
  expect(t.state.status).toBe("正在断开");
  expect(write).not.toHaveBeenCalled();
  await stopping;
  expect(t.state.status).toBe("已断开");
});

it("keeps a timed out stop read-only until the final frame and then permits reconnecting", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  t.paste("");
  await t.paste("display version");
  vi.mocked(invoke).mockRejectedValueOnce("cleanup timed out");
  await expect(t.stop(false)).rejects.toBe("cleanup timed out");
  expect(t.state.status).toBe("正在断开");
  t.paste("late clipboard");
  deliver({ type: "end" });
  expect(t.state.status).toBe("已断开");
  t.connect();
  expect(t.attempt()).toBe(2);
  t.paste("not ready yet");
  expect(paste).toHaveBeenCalledTimes(1);
  expect(paste).toHaveBeenCalledWith("display version");
  await t.stop(true);
});

it("updates the PowerShell ANSI palette in a running tab", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  try {
    for (const index of [0, 1]) {
      prefs.selected = index;
      await nextTick();
      const s = scheme.value;
      expect(options.theme).toMatchObject({
        background: s.background,
        foreground: s.foreground,
        white: s.foreground,
        brightMagenta: s.keyword,
        magenta: s.keyword,
        brightGreen: s.date,
        brightCyan: s.info,
        brightRed: s.alert,
      });
    }
  } finally {
    prefs.selected = 0;
    await t.stop(true);
  }
});
it("keeps large UTF-8 pastes in order and under the IPC per-frame limit", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  const text = "x".repeat(32767) + "中\r文" + "y".repeat(32768);
  await Promise.all([t.input(text), t.input("last")]);
  const parts = vi
    .mocked(invoke)
    .mock.calls.filter(([cmd]) => cmd === "input")
    .map(([, args]) => args as { seq: number; bytes: number[] });
  expect(parts.map((p) => p.seq)).toEqual([1, 2, 3, 4]);
  expect(parts.every((p) => p.bytes.length <= 32768)).toBe(true);
  expect(
    parts
      .map((p) =>
        new TextDecoder("utf-8", { fatal: true }).decode(
          Uint8Array.from(p.bytes),
        ),
      )
      .join(""),
  ).toBe(text + "last");
  await t.stop(true);
});
it("scopes recording to one attempt and clears the indicator on write error and disconnect", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  vi.mocked(invoke).mockResolvedValueOnce("FW.txt");
  expect(await t.toggleLog()).toBe("FW.txt");
  expect(invoke).toHaveBeenLastCalledWith("set_recording", {
    target: { session: t.id, attempt: 1 },
    enabled: true,
  });
  expect(t.state.logPath).toBe("FW.txt");
  deliver({ type: "logerror", manual: false });
  expect(t.state.logPath).toBe("FW.txt");
  deliver({ type: "logerror", manual: true });
  expect(t.state.logPath).toBe("");
  expect(t.state.status).toBe("已连接");
  let finish!: (path: string) => void;
  vi.mocked(invoke).mockReturnValueOnce(
    new Promise<string>((resolve) => (finish = resolve)),
  );
  const waiting = t.toggleLog();
  deliver({ type: "end" });
  finish("expired.txt");
  await waiting;
  expect(t.state.logPath).toBe("");
  await t.stop(true);
});

it("reserves clipboard order and never sends Enter alone on a failed read", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  let finish!: (v: string) => void;
  const source = new Promise<string>((r) => (finish = r));
  const first = t.paste(source);
  const enter = t.input("\r");
  await nextTick();
  finish("show\nnext");
  await Promise.all([first, enter]);
  await Promise.all([t.paste(Promise.resolve("")), t.input("\r")]);
  const writes = vi
    .mocked(invoke)
    .mock.calls.filter(([cmd]) => cmd === "input");
  expect(
    writes.map(([, p]) =>
      String.fromCharCode(...(p as { bytes: number[] }).bytes),
    ),
  ).toEqual(["show\rnext", "\r"]);
  await t.stop(true);
});
it("checks authorization again when the paste reaches the front of the queue", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  let permitted = true;
  const prior = t.input("first");
  const paste = t.paste("never", () => permitted);
  permitted = false;
  await prior;
  expect(await paste).toBe(false);
  expect(
    vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "input"),
  ).toHaveLength(1);
  await t.stop(true);
});

it("cannot revive a disposed tab during a slower sibling close", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  await Promise.all([t.stop(true), t.stop(true)]);
  t.connect();
  expect(
    vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "open"),
  ).toHaveLength(1);
  expect(
    vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === "stop"),
  ).toHaveLength(1);
});

it("keeps final log errors across End without reviving failed recording or leaking into reconnect", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  let finish!: (path: string) => void;
  vi.mocked(invoke).mockReturnValueOnce(
    new Promise<string>((resolve) => (finish = resolve)),
  );
  const waiting = t.toggleLog();
  deliver({ type: "logerror", manual: true });
  finish("stale.txt");
  expect(await waiting).toBeUndefined();
  expect(t.state.logPath).toBe("");
  deliver({ type: "end", error: "断线" });
  deliver({ type: "logerror", manual: false });
  expect(t.state.error).toContain("手动日志");
  expect(t.state.error).toContain("自动日志");
  expect(t.state.error).toContain("断线");
  t.connect();
  deliver({ type: "logerror", manual: false });
  expect(t.state.error).toBe("");
  await t.stop(true);
});

it("closes bracketed paste on the original target when authority expires mid-frame", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  bracketed = true;
  try {
    let valid = true;
    vi.mocked(invoke).mockImplementationOnce(async () => {
      valid = false;
    });
    const done = t.paste("中".repeat(24000), () => valid);
    const enter = t.input("\r");
    expect(await done).toBe(false);
    expect(await enter).toBe(false);
    const writes = vi
      .mocked(invoke)
      .mock.calls.filter(([cmd]) => cmd === "input")
      .map(([, args]) =>
        new TextDecoder("utf-8", { fatal: true }).decode(
          Uint8Array.from((args as { bytes: number[] }).bytes),
        ),
      );
    expect(writes).toEqual(["\x1b[200~" + "中".repeat(10920), "\x1b[201~"]);
  } finally {
    bracketed = false;
    await t.stop(true);
  }
});
it("surfaces final log failure before exit and allows a second close", async () => {
  const { t, deliver } = opened();
  deliver({ type: "ready" });
  vi.mocked(invoke).mockImplementationOnce(async () => {
    deliver({ type: "logerror", manual: true });
    deliver({ type: "end" });
  });
  await expect(t.stop(false)).rejects.toContain("手动日志");
  expect(t.state.status).toBe("已断开");
  await t.stop(true);
});
