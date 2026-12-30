import { Channel, invoke } from "@tauri-apps/api/core";
import { reactive } from "vue";
import type { Config } from "./connections";

type Target = [number, number];
type Overlay = HTMLElement | "modal" | null;
type Event = {
  target: Target;
  generation: number;
  phase:
    | "connecting"
    | "tls"
    | "auth"
    | "certificate"
    | "waiting"
    | "ready"
    | "retry"
    | "failed"
    | "closed"
    | "capture"
    | "release"
    | "display"
    | "dismiss";
  detail: string;
  category?:
    "network" | "certificate" | "authentication" | "protocol" | "render";
  fingerprint?: string;
};
type Action = "release" | "win" | "sas" | "trust" | "reject";
type DesktopConfig = Extract<Config, { kind: "RDP" }>;

// Pixels, keystrokes and clipboard data never go through WebView2.
export function desktop(host: HTMLElement, id: number) {
  const info = reactive({ phase: "", input: "", dynamic: false });
  let target: Target | undefined;
  let generation = 0;
  let opening: Promise<void> | undefined;
  let closing: Promise<void> | undefined;
  let covered = false,
    overlay: Overlay = null;
  let observer: ResizeObserver | undefined;
  let refresh: (() => void) | undefined;
  let timer = 0;
  function bounds() {
    const r = host.getBoundingClientRect();
    const x = Math.round(r.left * devicePixelRatio),
      y = Math.round(r.top * devicePixelRatio);
    return [
      x,
      y,
      Math.round((r.left + r.width) * devicePixelRatio) - x,
      Math.round((r.top + r.height) * devicePixelRatio) - y,
    ];
  }
  function placement(c: DesktopConfig, initial?: number[]) {
    if (!covered && overlay && overlay !== "modal") {
      const rect = initial ?? bounds(),
        m = overlay.getBoundingClientRect();
      const radius =
        parseFloat(getComputedStyle(overlay).borderBottomLeftRadius) || 0;
      if (m.width > 0 && m.height > 0)
        return {
          rect,
          blocked: false,
          fullscreen: c.fullscreen,
          clip: [
            Math.floor(m.left * devicePixelRatio) - rect[0],
            Math.floor(m.top * devicePixelRatio) - rect[1],
            Math.ceil(m.right * devicePixelRatio) - rect[0],
            Math.ceil(m.bottom * devicePixelRatio) - rect[1],
            Math.round(radius * devicePixelRatio),
          ],
        };
    }
    const blocked = covered || !!overlay;
    const rect = blocked ? [0, 0, 0, 0] : (initial ?? bounds());
    return { rect, blocked, fullscreen: c.fullscreen };
  }
  function close() {
    if (closing) return closing;
    const old = target,
      pending = opening;
    target = undefined;
    refresh = undefined;
    observer?.disconnect();
    clearInterval(timer);
    Object.assign(info, { phase: "", input: "", dynamic: false });
    if (!old) return Promise.resolve();
    const release = () => invoke<void>("rdp_close", { target: old });
    closing = (pending ? pending.then(release, () => {}) : release()).finally(
      () => {
        closing = undefined;
      },
    );
    return closing;
  }
  async function action(action: Action, fingerprint?: string) {
    const dest = target,
      serial = generation;
    if (!dest) return;
    try {
      await invoke("rdp_action", {
        target: dest,
        generation: serial,
        action,
        fingerprint,
      });
    } catch (e) {
      if (target === dest && generation === serial) info.input = String(e);
    }
  }
  async function start(
    attempt: number,
    c: DesktopConfig,
    secret: string | null,
    status: (v: number, error?: string, fingerprint?: string) => void,
    saved?: { id: number; version: number },
  ) {
    if (closing) await closing;
    if (target) throw new Error("远程桌面仍在运行");
    const dest: Target = [id, attempt];
    const channel = new Channel<Event>();
    const b = bounds(),
      initial = placement(c, b);
    target = dest;
    generation = 1;
    info.phase = "正在连接";
    let busy = false,
      dirty = false,
      last = JSON.stringify(initial);
    async function finish(error?: string) {
      if (target !== dest) return;
      await close().catch(() => {});
      status(0, error);
    }
    channel.onmessage = (e) => {
      if (
        target !== dest ||
        e.target[0] !== id ||
        e.target[1] !== attempt ||
        e.generation < generation
      )
        return;
      if (e.generation > generation) {
        generation = e.generation;
        info.dynamic = false;
        info.input = "";
      }
      switch (e.phase) {
        case "dismiss":
          if (!covered && overlay && overlay !== "modal")
            host.dispatchEvent(
              new CustomEvent("rdp-dismiss", { bubbles: true }),
            );
          return;
        case "closed":
        case "failed":
          void finish(e.detail);
          return;
        case "display":
          info.dynamic = true;
          return;
        case "capture":
        case "release":
          info.input = e.detail;
          return;
        case "ready":
          info.phase = "";
          status(1);
          return;
        case "certificate":
          info.phase = "请验证远程证书";
          status(2, e.detail, e.fingerprint);
          return;
        default:
          info.phase = e.detail;
          status(2);
      }
    };
    try {
      opening = invoke<void>("rdp_open", {
        target: dest,
        config: { ...c },
        secret,
        saved,
        channel,
        ...initial,
        size: b.slice(2),
      });
      await opening;
    } catch (error) {
      if (target !== dest) return;
      target = undefined;
      info.phase = "";
      throw error;
    } finally {
      opening = undefined;
    }
    if (target !== dest) return;
    async function sync() {
      if (target !== dest) return;
      if (busy) {
        dirty = true;
        return;
      }
      const view = placement(c),
        key = JSON.stringify(view);
      if (last === key) return;
      busy = true;
      last = key;
      try {
        await invoke("rdp_view", { target: dest, ...view });
      } catch (e) {
        await finish(String(e));
      } finally {
        busy = false;
        if (dirty) {
          dirty = false;
          void sync();
        }
      }
    }
    refresh = sync;
    // ResizeObserver misses a pure offset or DPI change. A stationary view
    // incurs no IPC, and a hidden desktop never forces layout.
    timer = window.setInterval(() => {
      if (!covered && overlay !== "modal") void sync();
    }, 1000);
    void sync();
  }
  return {
    start,
    close,
    action,
    info,
    update() {
      refresh?.();
    },
    cover(value: boolean, menu: Overlay = null) {
      covered = value;
      const next = value ? null : menu;
      if (next !== overlay) {
        observer?.disconnect();
        overlay = next;
        if (
          overlay &&
          overlay !== "modal" &&
          typeof ResizeObserver !== "undefined"
        ) {
          observer ??= new ResizeObserver(() => refresh?.());
          observer.observe(overlay);
        }
      }
      refresh?.();
    },
  };
}
