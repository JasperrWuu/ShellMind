import { scrollbar } from "./scrollbar";
import { desktop } from "./rdp";
import { Channel, invoke } from "@tauri-apps/api/core";
import { Terminal } from "@xterm/xterm";
import { SearchAddon } from "@xterm/addon-search";
import { FitAddon } from "@xterm/addon-fit";
import { computed, reactive, nextTick, watchEffect } from "vue";
import { dark, fontFamily, fontHeight, prefs, scheme } from "./appearance";
import { highlightTerminal } from "./highlight";
import { recentSnapshot } from "./agentSnapshot";

import { address, type Profile } from "./connections";
type Challenge = { algorithm: string; fingerprint: string };
type Frame =
  | ({ type: "trust" } & Challenge)
  | { type: "ready" }
  | { type: "logerror"; manual: boolean }
  | ArrayBuffer
  | { type: "end"; error?: string };
type Status = "正在连接" | "已连接" | "已断开" | "连接失败" | "正在断开";
let counter = 0;
const encoder = new TextEncoder();
// Share the same theme object across tabs. xterm invalidates the whole screen
// if it sees a new theme, even when only the font or cursor shape changed.
const theme = computed(() => {
  const s = scheme.value;
  return {
    background: s.background,
    foreground: s.foreground,
    cursor: s.cursor,
    cursorAccent: s.background,
    selectionBackground: dark.value ? "#554335" : "#e6c3ae",
    red: s.alert,
    green: s.date,
    yellow: s.info,
    blue: dark.value ? "#86B7F4" : "#275DA9",
  };
});
const powershellTheme = computed(() => {
  const s = scheme.value;
  return {
    ...theme.value,
    magenta: s.keyword,
    cyan: s.info,
    white: s.foreground,
    brightBlack: dark.value ? "#BCBBB7" : "#6B6860",
    brightRed: s.alert,
    brightGreen: s.date,
    brightYellow: s.info,
    brightBlue: theme.value.blue,
    brightMagenta: s.keyword,
    brightCyan: s.info,
    brightWhite: s.foreground,
  };
});

type InputBridge = {
  active: (id: number) => boolean;
  mirror: (id: number, data: string, backspace?: boolean) => void;
  failed: (id: number) => void;
};
export function session(initial: Profile, bridge?: InputBridge) {
  const id = ++counter;
  const profile = reactive(initial);
  const label = () =>
    profile.name ||
    address(profile.config) +
      (profile.config.kind === "Terminal" ? " " + id : "");
  const state = reactive({
    status: "正在连接" as Status,
    cols: 0,
    rows: 0,
    error: "",
    challenge: null as Challenge | null,
    history: "",
    logPath: "",
    logBusy: false,
  });
  const host = document.createElement("div");
  host.className = "screen";
  let search: SearchAddon | undefined;
  let writeInput:
    | ((bytes: Uint8Array, valid?: () => boolean) => Promise<boolean>)
    | undefined;
  let term: Terminal | undefined, fit: FitAddon | undefined;
  let attempt = 0,
    opening = Promise.resolve(),
    stopping = false,
    registered = false;
  const target = () => ({ session: id, attempt });
  let activity = { attempt: 0, pending: 0, output: 0 };
  const liveView = () =>
    state.status === "已连接" &&
    profile.config.kind !== "RDP" &&
    activity.attempt === attempt;
  function report(err: unknown) {
    state.error = String(err);
    bridge?.failed(id);
  }
  function ended(error?: string) {
    state.logPath = "";
    state.logBusy = false;
    // Native cleanup can time out before the worker's final frame arrives.
    if (state.status === "正在断开") {
      state.status = "已断开";
      return;
    }
    // Only this attempt's ready state counts. The old screen can still be
    // visible when a reconnect fails before it reaches the remote endpoint.
    if (state.status !== "正在连接" && state.status !== "已连接") return;
    state.challenge = null;
    if (term) term.options.disableStdin = true;
    state.status = error && state.status === "正在连接" ? "连接失败" : "已断开";
    state.error = error || "";
  }
  function layout() {
    if (!term || !fit || !host.clientWidth || !host.clientHeight) return;
    const size = fit.proposeDimensions();
    if (!size) return;
    // Match the PTY limits on very large or high-DPI monitors.
    const cols = Math.min(1000, size.cols),
      rows = Math.min(500, size.rows);
    if (term.cols !== cols || term.rows !== rows) term.resize(cols, rows);
    if (state.cols === term.cols && state.rows === term.rows) return;
    state.cols = term.cols;
    state.rows = term.rows;
    const dest = target();
    if (state.status === "已连接")
      invoke("resize", {
        target: dest,
        cols: term.cols,
        rows: term.rows,
      }).catch((e) => {
        if (dest.attempt === attempt && state.status === "已连接") report(e);
      });
  }
  const rdp = desktop(host, id);
  let motion: Animation | undefined;
  const observer = new ResizeObserver(() => {
    // Fit the PTY once at rest. Resizing each frame can redraw the remote prompt.
    const main = host.closest("main");
    const sliding =
      main &&
      ["aside", ".agent"]
        .flatMap(
          (selector) => main.querySelector(selector)?.getAnimations?.() ?? [],
        )
        .find(
          (a) =>
            "transitionProperty" in a &&
            String(a.transitionProperty).startsWith("margin-"),
        );
    if (!sliding) layout();
    else if (sliding !== motion) {
      motion = sliding;
      sliding.finished
        .catch(() => {})
        .then(() => {
          if (motion === sliding && host.isConnected) layout();
        });
    }
    rdp.update();
  });
  observer.observe(host);
  let detach: (() => void) | undefined;
  function mount(dest: ReturnType<typeof target>) {
    detach?.();
    term?.dispose();
    const x = new Terminal({
      scrollback: 5000,
      allowProposedApi: false,
    });
    const unwatch = watchEffect(() => {
      x.options = {
        fontFamily: fontFamily.value,
        fontSize: prefs.size,
        fontWeight: prefs.weight,
        fontWeightBold: Math.min(900, prefs.weight + 300),
        lineHeight: (fontHeight.value + prefs.line) / fontHeight.value,
        letterSpacing: prefs.letter,
        cursorBlink: prefs.blink,
        cursorStyle: prefs.shape,
        cursorInactiveStyle: prefs.shape,
        theme:
          profile.config.kind === "Terminal" &&
          profile.config.shell === "PowerShell"
            ? powershellTheme.value
            : theme.value,
      };
      if (term === x)
        nextTick(() => {
          if (term === x) layout();
        });
    });
    search = undefined;
    term = x;
    fit = new FitAddon();
    x.loadAddon(fit);
    const online = () =>
      term === x && state.status === "已连接" && dest.attempt === attempt;
    // xterm parses multiple writes in one pass. Both backends accept the
    // highest contiguous parsed sequence as a cumulative acknowledgement.
    let parsed = 0;
    x.onWriteParsed(() => {
      if (!parsed || !online()) return;
      const b = x.buffer?.active;
      const prompt = b
        ?.getLine(b.baseY + b.cursorY)
        ?.translateToString?.(true)
        ?.slice(0, 512);
      invoke("ack", { target: dest, seq: parsed, prompt }).catch((e) => {
        if (online()) report(e);
      });
      parsed = 0;
    });
    // Late parser and IPC callbacks own only the previous attempt's counters.
    const io = { attempt: dest.attempt, pending: 0, output: 0 };
    activity = io;
    let seq = 0,
      inputChain = Promise.resolve();
    function send(bytes: Uint8Array, valid?: () => boolean) {
      if (!online()) return Promise.resolve(false);
      if (io.pending >= 32) {
        report("终端繁忙，本次输入未发送");
        return Promise.resolve(false);
      }
      io.pending++;
      let ok = false;
      inputChain = inputChain
        .then(async () => {
          // A multiline paste is one queue item. Split only the IPC payload
          // so later keys cannot interrupt it or split UTF-8 characters.
          for (let start = 0; start < bytes.length;) {
            if (!online() || valid?.() === false) return;
            let end = Math.min(start + 32768, bytes.length);
            while (
              end > start &&
              end < bytes.length &&
              (bytes[end] & 0xc0) === 0x80
            )
              end--;
            if (end === start) end = start + 32768;
            await invoke("input", {
              target: dest,
              seq: seq + 1,
              bytes: Array.from(
                start === 0 && end === bytes.length
                  ? bytes
                  : bytes.subarray(start, end),
              ),
            });
            seq++;
            start = end;
          }
          ok = true;
        })
        .catch((e) => {
          if (online()) report(e);
        })
        .finally(() => io.pending--);
      return inputChain.then(() => ok);
    }
    writeInput = send;
    // Only keyboard events and committed text may be mirrored. Device replies,
    // focus reporting and mouse protocols also arrive on xterm's onData.
    let key: string | undefined;
    x.onKey?.((event) => {
      key = event.key;
    });
    x.onData((data) => {
      const human = key === data || !/[\x00-\x1f\x7f-\x9f]/.test(data);
      key = undefined;
      if (!online()) return;
      void send(encoder.encode(data));
      if (human && host.contains(document.activeElement))
        bridge?.mirror(id, data);
    });
    x.onBinary((data) => send(Uint8Array.from(data, (ch) => ch.charCodeAt(0))));
    x.attachCustomKeyEventHandler((e) => {
      if (
        e.key === "Backspace" &&
        !e.isComposing &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.metaKey
      ) {
        if (e.type === "keydown") {
          e.preventDefault();
          const del = ["SSH", "Terminal"].includes(profile.config.kind);
          void send(Uint8Array.of(del !== e.shiftKey ? 127 : 8));
          bridge?.mirror(id, "", e.shiftKey);
        }
        return false;
      }
      if (
        e.type === "keydown" &&
        e.ctrlKey &&
        !e.shiftKey &&
        !e.altKey &&
        e.key.toLowerCase() === "c" &&
        x.hasSelection()
      ) {
        navigator.clipboard.writeText(x.getSelection()).catch(report);
        x.clearSelection();
        return false;
      }
      return true;
    });
    x.open(host);
    const removeRail = scrollbar(host, x);
    const removeHighlight = highlightTerminal(x);
    detach = () => {
      unwatch();
      removeHighlight?.();
      removeRail();
    };
    state.cols = state.rows = 0;
    layout();
    if (
      host.clientWidth &&
      (!bridge || bridge.active(id)) &&
      !document.querySelector("dialog[open]")
    )
      x.focus();
    return (frame: ArrayBuffer) => {
      if (!online()) return;
      if (frame.byteLength < 4) return report("终端输出帧不完整");
      const n = new DataView(frame).getUint32(0, true);
      x.write(new Uint8Array(frame, 4), () => {
        parsed = n;
        io.output++;
      });
    };
  }
  function connect(secret: string | null = null, updated?: Profile) {
    if (
      stopping ||
      (attempt && ["正在连接", "已连接", "正在断开"].includes(state.status))
    )
      return;
    if (updated) Object.assign(profile, updated);
    const saved =
      secret === null && profile.hasSecret
        ? { id: profile.id, version: profile.version }
        : undefined;
    state.challenge = null;
    const dest = { session: id, attempt: ++attempt };
    state.status = "正在连接";
    state.logPath = "";
    state.logBusy = false;
    state.error = "";
    if (profile.config.kind === "RDP") {
      opening = rdp
        .start(
          dest.attempt,
          profile.config,
          secret,
          (value, error) => {
            if (attempt !== dest.attempt || state.status === "正在断开") return;
            if (value === 1) {
              state.status = "已连接";
              if (bridge?.active(id)) rdp.focus();
            } else ended(error);
          },
          saved,
        )
        .catch((e) => {
          if (attempt === dest.attempt) ended(String(e));
        });
      return;
    }
    const channel = new Channel<Frame>();
    let write: ReturnType<typeof mount> | undefined;
    channel.onmessage = (f) => {
      if (attempt !== dest.attempt) return;
      if (f instanceof ArrayBuffer) return write?.(f);
      if (f.type === "logerror") {
        if (f.manual) state.logPath = "";
        if (state.status === "正在连接" || state.status === "已连接")
          state.error =
            (f.manual ? "手动" : "自动") +
            "日志写入失败，请检查仓库目录和磁盘空间";
        return;
      }
      if (f.type === "trust") {
        if (state.status === "正在连接") state.challenge = f;
        return;
      }
      if (f.type === "ready") {
        if (state.status === "正在连接") {
          state.challenge = null;
          state.history = address(profile.config);
          state.status = "已连接";
          write = mount(dest);
        }
      } else ended(f.error);
    };
    opening = invoke<void>("open", {
      target: dest,
      name: profile.name,
      size: [state.cols || 100, state.rows || 30],
      config: JSON.parse(JSON.stringify(profile.config)),
      secret,
      saved,
      channel,
    })
      .then(() => {
        registered = true;
      })
      .catch((e) => {
        if (attempt !== dest.attempt) return;
        attempt--;
        ended(String(e));
      });
  }
  async function stop(remove: boolean) {
    // Block late ready/trust frames immediately, even while open is pending.
    stopping = true;
    state.status = "正在断开";
    state.logPath = "";
    state.logBusy = false;
    state.challenge = null;
    state.error = "";
    if (term) term.options.disableStdin = true;
    try {
      await opening;
      if (profile.config.kind === "RDP") await rdp.close();
      if (registered) await invoke("stop", { target: target(), remove });
    } finally {
      stopping = false;
    }
    state.status = "已断开";
    state.challenge = null;
    if (remove) {
      attempt++;
      observer.disconnect();
      detach?.();
      term?.dispose();
      host.remove();
    }
  }
  return {
    id,
    get label() {
      return label();
    },
    profile,
    rdp,
    answer: async (challenge: Challenge, accept: boolean) => {
      if (state.challenge !== challenge) return;
      state.challenge = null;
      const dest = target();
      await invoke("answer", { target: dest, accept }).catch((e) => {
        if (attempt === dest.attempt && state.status === "正在连接") report(e);
      });
    },
    state,
    host,
    attempt: () => attempt,
    async toggleLog() {
      if (
        state.logBusy ||
        state.status !== "已连接" ||
        profile.config.kind === "RDP"
      )
        return;
      const dest = target();
      state.logBusy = true;
      try {
        const path = await invoke<string | null>("set_recording", {
          target: dest,
          enabled: !state.logPath,
        });
        if (attempt !== dest.attempt || state.status !== "已连接") return;
        state.logPath = path ?? "";
        return path;
      } finally {
        if (attempt === dest.attempt) state.logBusy = false;
      }
    },
    input(data: string, valid?: () => boolean) {
      return (
        writeInput?.(encoder.encode(data), valid) ?? Promise.resolve(false)
      );
    },
    inputPending: () => liveView() && activity.pending > 0,
    outputVersion: () => (liveView() ? activity.output : 0),
    snapshot(maxChars?: number) {
      return liveView() && term?.buffer?.active
        ? recentSnapshot(term.buffer.active, term.cols, maxChars)
        : { text: "", truncated: false };
    },
    prompt() {
      const b = term?.buffer?.active;
      return b?.getLine(b.baseY + b.cursorY)?.translateToString(true) ?? "";
    },
    find(text: string, back = false) {
      if (!term) return false;
      if (!search) {
        search = new SearchAddon();
        term.loadAddon(search);
      }
      return back ? search.findPrevious(text) : search.findNext(text);
    },
    scroll(action: string) {
      if (action === "top") term?.scrollToTop();
      if (action === "bottom") term?.scrollToBottom();
      if (action === "up" || action === "down")
        term?.scrollPages(action === "up" ? -1 : 1);
    },
    clear: () => term?.clear(),
    selection: () => term?.getSelection() ?? "",
    selectAll: () => term?.selectAll(),
    paste: (text: string) => {
      if (text && state.status === "已连接") term?.paste(text);
    },
    connect,
    stop,
    focus: () =>
      nextTick(() => {
        if (profile.config.kind === "RDP") {
          if (state.status === "已连接" && bridge?.active(id)) rdp.focus();
          return;
        }
        layout();
        term?.focus();
      }),
  };
}
export type Session = ReturnType<typeof session>;
