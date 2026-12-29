import { invoke } from "@tauri-apps/api/core";

import type { Config } from "./connections";

// Menus cut into the live native surface. Dialogs use an in-memory frame
// underneath the browser's normal backdrop, shadows and antialiased corners.
type Overlay = HTMLElement | "modal" | null;

export function desktop(host: HTMLElement, id: number) {
  let target: [number, number] | undefined;
  let overlay: Overlay = null;
  let observer: ResizeObserver | undefined;
  let preview: HTMLCanvasElement | undefined;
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
    if (overlay === "modal") return { rect: [0, 0, 0, 0], modal: true };
    const rect = covered ? null : (bounds ?? hostBounds());
    if (!rect?.[2] || !rect[3]) return { rect: [0, 0, 0, 0] };
    const [x, y] = rect;
    if (!overlay) return { rect };
    const box = overlay.getBoundingClientRect();
    if (!box.width || !box.height) return { rect };
    const radius =
      parseFloat(getComputedStyle(overlay).borderBottomLeftRadius) || 0;
    return {
      rect,
      clip: [
        Math.floor(box.left * devicePixelRatio) - x,
        Math.floor(box.top * devicePixelRatio) - y,
        Math.ceil(box.right * devicePixelRatio) - x,
        Math.ceil(box.bottom * devicePixelRatio) - y,
        Math.round(radius * devicePixelRatio),
      ],
    };
  }
  function clearPreview() {
    preview?.remove();
    preview = undefined;
  }
  function showPreview(frame: ArrayBuffer) {
    const header = new DataView(frame);
    const width = header.getUint32(4, true);
    const height = header.getUint32(8, true);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext("2d");
    if (!context) return;
    const pixels = new Uint8ClampedArray(frame, 12);
    context.putImageData(new ImageData(pixels, width, height), 0, 0);
    clearPreview();
    preview = canvas;
    host.append(canvas);
  }
  function detachOverlay() {
    observer?.disconnect();
    overlay = null;
  }
  function update() {
    refresh?.();
  }
  async function close() {
    const old = target;
    target = undefined;
    detachOverlay();
    clearPreview();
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
        const result = await invoke<number | ArrayBuffer>("rdp_view", {
          target: dest,
          ...view,
        });
        if (target !== dest) return;
        // Only the transition from visible to modal returns pixels. Subsequent
        // status polls leave the same preview in place, even for nested dialogs.
        if (overlay !== "modal") clearPreview();
        else if (result instanceof ArrayBuffer) {
          try {
            showPreview(result);
          } catch {
            // A failed canvas allocation must not tear down a live connection.
            clearPreview();
          }
        }
        const value =
          typeof result === "number"
            ? result
            : new DataView(result).getInt32(0, true);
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
    cover(value: boolean, menu: Overlay = null) {
      covered = value;
      const next = covered ? null : menu;
      if (next !== overlay) {
        detachOverlay();
        overlay = next;
        if (overlay && overlay !== "modal") {
          observer ??= new ResizeObserver(update);
          observer.observe(overlay);
        }
      }
      update();
    },
  };
}
