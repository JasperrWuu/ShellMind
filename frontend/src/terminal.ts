import { scrollbar } from "./scrollbar";
import { desktop } from "./rdp";
import { Channel, invoke } from "@tauri-apps/api/core";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { reactive, nextTick } from "vue";
import { colors, typography } from "../../ShellMind-MVP/05-Spec/tokens.json";

import { address, type Profile } from "./connections";
type Challenge = { algorithm: string; fingerprint: string };
type Frame =
  | ({ type: "trust" } & Challenge)
  | { type: "ready" }
  | { type: "data"; seq: number; bytes: number[] }
  | { type: "end"; error?: string };
type Status = "正在连接" | "已连接" | "已断开" | "连接失败" | "正在断开";
let counter = 0;
export function session(initial: Profile) {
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
  });
  const host = document.createElement("div");
  host.className = "screen";
  let term: Terminal | undefined, fit: FitAddon | undefined;
  let attempt = 0,
    opening = Promise.resolve(),
    registered = false;
  const target = () => ({ session: id, attempt });
  function report(err: unknown) {
    state.error = String(err);
  }
  function layout() {
    if (!term || !fit || !host.clientWidth || !host.clientHeight) return;
    fit.fit();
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
        if (dest.attempt === attempt) report(e);
      });
  }
  const rdp = desktop(host, id);
  const observer = new ResizeObserver(() => {
    layout();
    rdp.update();
  });
  observer.observe(host);
  let removeRail: (() => void) | undefined;
  function mount() {
    removeRail?.();
    term?.dispose();
    const x = new Terminal({
      fontFamily: typography.terminal.join(", "),
      fontSize: 14,
      lineHeight: 1.5,
      scrollback: 5000,
      cursorBlink: true,
      allowProposedApi: false,
      theme: {
        background: colors.paper,
        foreground: colors.ink,
        cursor: colors.accent,
        selectionBackground: "#e6c3ae",
        red: colors.red,
        green: colors.green,
        yellow: colors.warn,
      },
    });
    term = x;
    fit = new FitAddon();
    x.loadAddon(fit);
    const dest = target();
    let seq = 0,
      pending = 0,
      inputChain = Promise.resolve();
    function send(bytes: Uint8Array) {
      if (term !== x || state.status !== "已连接" || dest.attempt !== attempt)
        return;
      if (bytes.length > 32768 || pending >= 32) {
        report("输入过长或终端繁忙，本次输入未发送");
        return;
      }
      pending++;
      inputChain = inputChain
        .then(async () => {
          if (
            term !== x ||
            state.status !== "已连接" ||
            dest.attempt !== attempt
          )
            return;
          await invoke("input", {
            target: dest,
            seq: seq + 1,
            bytes: Array.from(bytes),
          });
          seq++;
        })
        .catch((e) => {
          if (term === x && dest.attempt === attempt) report(e);
        })
        .finally(() => pending--);
    }
    x.onData((data) => send(new TextEncoder().encode(data)));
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
          send(Uint8Array.of(del !== e.shiftKey ? 127 : 8));
        }
        return false;
      }
      if (
        e.type === "keydown" &&
        e.ctrlKey &&
        e.key.toLowerCase() === "c" &&
        x.hasSelection()
      ) {
        navigator.clipboard.writeText(x.getSelection()).catch(report);
        x.clearSelection();
        return false;
      }
      return !(e.ctrlKey && e.key.toLowerCase() === "p");
    });
    x.open(host);
    removeRail = scrollbar(host, x);
    // xterm multiplies the font's measured cell height, not the CSS font size.
    const screen = host.querySelector<HTMLElement>(".xterm-screen");
    if (screen?.clientHeight) {
      x.options.lineHeight = Math.max(
        1,
        (21 * x.rows * x.options.lineHeight!) / screen.clientHeight,
      );
    }
    state.cols = state.rows = 0;
    layout();
    if (host.clientWidth && !document.querySelector("dialog[open]")) x.focus();
  }
  function connect(secret: string | null = null, updated?: Profile) {
    if (updated) Object.assign(profile, updated);
    const saved =
      secret === null && profile.hasSecret
        ? { id: profile.id, version: profile.version }
        : undefined;
    state.challenge = null;
    const dest = { session: id, attempt: ++attempt };
    state.status = "正在连接";
    state.error = "";
    if (profile.config.kind === "RDP") {
      opening = rdp
        .start(
          dest.attempt,
          profile.config,
          secret,
          (value, error) => {
            if (attempt !== dest.attempt || state.status === "正在断开") return;
            state.status =
              value === 1 ? "已连接" : error ? "连接失败" : "已断开";
            state.error = error || "";
          },
          saved,
        )
        .catch((e) => {
          state.status = "连接失败";
          report(e);
        });
      return;
    }
    const channel = new Channel<Frame>();
    channel.onmessage = (f) => {
      if (attempt !== dest.attempt) return;
      if (f.type === "trust") {
        state.challenge = f;
        return;
      }
      if (f.type === "ready") {
        state.challenge = null;
        state.history = address(profile.config);
        if (state.status === "正在连接") {
          state.status = "已连接";
          mount();
        }
      } else if (f.type === "data") {
        const x = term;
        if (state.status === "已连接")
          x?.write(new Uint8Array(f.bytes), () => {
            if (
              term === x &&
              attempt === dest.attempt &&
              state.status === "已连接"
            )
              invoke("ack", { target: dest, seq: f.seq }).catch((e) => {
                if (
                  term === x &&
                  state.status === "已连接" &&
                  attempt === dest.attempt
                )
                  report(e);
              });
          });
      } else {
        state.challenge = null;
        if (term) term.options.disableStdin = true;
        state.status = f.error ? "连接失败" : "已断开";
        state.error = f.error || "";
      }
    };
    opening = invoke<void>("open", {
      target: dest,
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
        attempt--;
        state.status = "连接失败";
        report(e);
      });
  }
  async function stop(remove: boolean) {
    await opening;
    state.status = "正在断开";
    state.challenge = null;
    if (term) term.options.disableStdin = true;
    if (profile.config.kind === "RDP") await rdp.close();
    if (registered) await invoke("stop", { target: target(), remove });
    state.status = "已断开";
    state.challenge = null;
    if (remove) {
      attempt++;
      observer.disconnect();
      removeRail?.();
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
      await invoke("answer", { target: target(), accept }).catch(report);
    },
    state,
    host,
    connect,
    stop,
    focus: () =>
      nextTick(() => {
        layout();
        term?.focus();
      }),
  };
}
export type Session = ReturnType<typeof session>;
