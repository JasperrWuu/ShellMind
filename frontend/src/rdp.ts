import { invoke } from "@tauri-apps/api/core";

import type { Config } from "./connections";

// Native child windows sit above WebView2. Leave a hole for floating menus
// while the rest of the remote desktop remains visible at its original size.
export function desktop(host: HTMLElement, id: number) {
  let target: [number, number] | undefined;
  let overlay: HTMLElement | null = null;
  let observer: ResizeObserver | undefined;
  let dropdownObserver: MutationObserver | undefined;
  let covered = false,
    timer = 0;
  let refresh: ((poll?: boolean) => void) | undefined;
  function hostBounds() {
    const r = host.getBoundingClientRect();
    const x = Math.round(r.left * devicePixelRatio);
    const y = Math.round(r.top * devicePixelRatio);
    // Round the edges, not independent widths, at fractional DPI.
    return [
      x,
      y,
      Math.round((r.left + r.width) * devicePixelRatio) - x,
      Math.round((r.top + r.height) * devicePixelRatio) - y,
    ];
  }
  function placement(bounds?: number[]) {
    const rect = covered ? null : (bounds ?? hostBounds());
    if (!rect?.[2] || !rect[3]) return { rect: [0, 0, 0, 0] };
    const [x, y] = rect;
    if (!overlay) return { rect };
    function cutout(el: HTMLElement | null) {
      if (!el) return;
      const box = el.getBoundingClientRect();
      if (!box.width || !box.height) return;
      const radius =
        parseFloat(getComputedStyle(el).borderBottomLeftRadius) || 0;
      return [
        Math.floor(box.left * devicePixelRatio) - x,
        Math.floor(box.top * devicePixelRatio) - y,
        Math.ceil(box.right * devicePixelRatio) - x,
        Math.ceil(box.bottom * devicePixelRatio) - y,
        Math.round(radius * devicePixelRatio),
      ];
    }
    const clip = cutout(overlay);
    if (overlay instanceof HTMLDialogElement)
      return {
        rect,
        clip,
        modal: true,
        popup: cutout(overlay.querySelector(".locations")),
      };
    return { rect, clip };
  }
  function detachOverlay() {
    observer?.disconnect();
    dropdownObserver?.disconnect();
    overlay = null;
  }
  function update() {
    refresh?.();
  }
  async function close() {
    const old = target;
    target = undefined;
    detachOverlay();
    clearTimeout(timer);
    refresh = undefined;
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

    const b = hostBounds(),
      initial = placement(b);
    await invoke("rdp_open", {
      target: dest,
      config: { ...c, resolution: c.fullscreen ? "auto" : c.resolution },
      secret,
      saved,
      ...initial,
      size: b.slice(2),
    });
    target = dest;
    const started = performance.now();
    let online = false,
      checking = false,
      dirty = false,
      last = JSON.stringify(initial);
    const schedule = () => {
      timer = window.setTimeout(
        () => sync(true),
        online && covered ? 2000 : 400,
      );
    };
    // Do not let an older poll overwrite a newer resize or tab visibility.
    // While the UI thread is busy, keep only the latest requested geometry.
    async function sync(poll = false) {
      if (target !== dest) return;
      if (checking) {
        dirty = true;
        return;
      }
      const view = placement();
      const key = JSON.stringify(view);
      if (!poll && last === key) return;
      last = key;
      clearTimeout(timer);
      checking = true;
      try {
        const value = await invoke<number>("rdp_view", {
          target: dest,
          ...view,
        });
        if (target !== dest) return;
        if (value === 1) {
          if (!online) status(value);
          online = true;
        } else if (
          value < 0 ||
          (value === 0 && (online || performance.now() - started > 1800)) ||
          (!online && performance.now() - started > 60000)
        ) {
          await close().catch(() => {});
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
        if (target === dest) {
          schedule();
          if (dirty) {
            dirty = false;
            update();
          }
        }
      }
    }
    refresh = sync;
    schedule();
    update();
  }
  return {
    start,
    close,
    update,
    cover(value: boolean, menu: HTMLElement | null = null) {
      covered = value;
      const next = covered ? null : menu;
      if (next !== overlay) {
        detachOverlay();
        overlay = next;
        if (overlay) {
          observer ??= new ResizeObserver(update);
          observer.observe(overlay);
          if (overlay instanceof HTMLDialogElement) {
            dropdownObserver ??= new MutationObserver(update);
            dropdownObserver.observe(overlay, {
              childList: true,
              subtree: true,
              attributes: true,
              attributeFilter: ["style"],
            });
          }
        }
      }
      update();
    },
  };
}
