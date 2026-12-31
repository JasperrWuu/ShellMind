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
let parsed: () => void;
vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    buffer = {
      active: {
        length: 1,
        getNullCell: () => ({}),
        getLine: () => ({
          length: 2,
          isWrapped: false,
          getCell: (x: number) => ({
            getWidth: () => 1,
            isInvisible: () => false,
            getChars: () => "ok"[x],
          }),
        }),
      },
    };
    get options() {
      return options;
    }
    set options(value: typeof options) {
      options = value;
    }
    write = write;
    paste = paste;
    onWriteParsed(fn: () => void) {
      parsed = fn;
    }
    onData() {}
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
it("isolates snapshot eligibility, pending input and parsed output from earlier attempts", async () => {
  const { t, deliver } = opened();
  expect(t.snapshot().text).toBe("");
  deliver({ type: "ready" });
  expect(t.snapshot()).toEqual({ text: "ok", truncated: false });
  expect(t.snapshot(1)).toEqual({ text: "k", truncated: true });
  deliver(frame(1));
  expect(t.outputVersion()).toBe(0);
  write.mock.calls[0][1]();
  expect(t.outputVersion()).toBe(1);
  deliver(frame(2));
  const sent = t.input("hello");
  expect(t.inputPending()).toBe(true);
  await sent;
  expect(t.inputPending()).toBe(false);
  deliver({ type: "end" });
  expect(t.snapshot().text).toBe("");
  t.connect();
  expect(t.snapshot().text).toBe("");
  const retry = vi.mocked(invoke).mock.lastCall![1] as OpenMessage;
  retry.channel.onmessage({ type: "ready" });
  write.mock.calls[1][1]();
  expect(t.outputVersion()).toBe(0);
  expect(t.snapshot().text).toBe("ok");
  await t.stop(true);
  expect(t.snapshot().text).toBe("");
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
  t.paste("display version");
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
