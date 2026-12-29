import { invoke } from "@tauri-apps/api/core";

import type { Config } from "./connections";

// Native child windows sit above WebView2. Leave a hole for search results
// while the rest of the remote desktop remains visible at its original size.
export function desktop(host: HTMLElement, id: number) {
  let target: [number, number] | undefined;
  let overlay: HTMLElement | null = null;
  let observer: ResizeObserver | undefined;
  let covered = false,
    last = "",
    timer = 0,
    checking = false;
  function placement(r = host.getBoundingClientRect()) {
    if (covered || !r.width || !r.height) return { rect: [0, 0, 0, 0] };
    const rect = [r.left, r.top, r.width, r.height].map((v) =>
      Math.round(v * devicePixelRatio),
    );
    const menu = overlay?.getBoundingClientRect();
    if (!menu?.width || !menu.height) return { rect };
    // The native region uses exclusive right/bottom coordinates, in host pixels.
    const clip = [
      Math.floor(menu.left * devicePixelRatio) - rect[0],
      Math.floor(menu.top * devicePixelRatio) - rect[1],
      Math.ceil(menu.right * devicePixelRatio) - rect[0],
      Math.ceil(menu.bottom * devicePixelRatio) - rect[1],
    ];
    return { rect, clip };
  }
  function update() {
    if (!target) return;
    const view = placement();
    const key = JSON.stringify(view);
    if (last === key) return;
    last = key;
    void invoke("rdp_view", { target, ...view }).catch(() => {
      last = "";
    });
  }
  async function close() {
    const old = target;
    target = undefined;
    observer?.disconnect();
    observer = undefined;
    overlay = null;
    clearInterval(timer);
    last = "";
    if (old) await invoke("rdp_close", { target: old });
  }
  async function start(
    attempt: number,
    c: Extract<Config, { kind: "RDP" }>,
    secret: string | null,
    status: (v: number, error?: string) => void,
    saved?: { id: number; version: number },
  ) {
    const dest: [number, number] = [id, attempt];

    const b = host.getBoundingClientRect();
    await invoke("rdp_open", {
      target: dest,
      config: { ...c, resolution: c.fullscreen ? "auto" : c.resolution },
      secret,
      saved,
      ...placement(b),
      size: [
        Math.round(b.width * devicePixelRatio),
        Math.round(b.height * devicePixelRatio),
      ],
    });
    target = dest;
    update();
    const started = performance.now();
    let online = false;
    timer = window.setInterval(async () => {
      if (checking || target !== dest) return;
      checking = true;
      try {
        const value = await invoke<number>("rdp_view", {
          target: dest,
          ...placement(),
        });
        if (target !== dest) return;
        if (value === 1) {
          online = true;
          status(value);
        } else if (
          value < 0 ||
          (value === 0 && (online || performance.now() - started > 1800)) ||
          (!online && performance.now() - started > 60000)
        ) {
          await close();
          status(
            0,
            online
              ? ""
              : "远程桌面未能建立连接，请检查地址、凭据和远程桌面服务。",
          );
        }
      } catch (e) {
        if (target === dest) {
          await close().catch(() => {});
          status(0, String(e));
        }
      } finally {
        checking = false;
      }
    }, 400);
  }
  return {
    start,
    close,
    update,
    cover(value: boolean, results: HTMLElement | null = null) {
      covered = value;
      const next = covered ? null : results;
      if (next !== overlay) {
        observer?.disconnect();
        overlay = next;
        if (overlay) {
          observer ??= new ResizeObserver(update);
          observer.observe(overlay);
        }
      }
      update();
    },
  };
}
