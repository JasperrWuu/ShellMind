import { invoke } from "@tauri-apps/api/core";

import type { Config } from "./connections";

// Menus cut into the live native surface. Dialogs use an in-memory frame
// underneath the browser's normal backdrop, shadows and antialiased corners.
type Overlay = HTMLElement | "modal" | null;
type FocusResult = { state: number; focused: boolean };
type FocusRequest = {
  events: AbortController;
  expires: number;
  ready: boolean;
  retry?: number;
};
const retryDelay = 80;

export function desktop(host: HTMLElement, id: number) {
  let target: [number, number] | undefined;
  let overlay: Overlay = null;
  let observer: ResizeObserver | undefined;
  let preview: HTMLCanvasElement | undefined;
  let painted = false,
    revision = 0;
  let focusRequest: FocusRequest | undefined;
  let cancelPaint: (() => void) | undefined;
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
    if (overlay === "modal")
      return painted
        ? { rect: [0, 0, 0, 0] }
        : { rect: [0, 0, 0, 0], modal: true };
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
  function afterPaint() {
    // The first callback precedes layout/paint. Leave one full frame for
    // WebView2 to composite the canvas and backdrop before hiding the HWND.
    return new Promise<void>((resolve) => {
      let frame = requestAnimationFrame(() => {
        frame = requestAnimationFrame(() => {
          cancelPaint = undefined;
          resolve();
        });
      });
      cancelPaint = () => {
        cancelAnimationFrame(frame);
        cancelPaint = undefined;
        resolve();
      };
    });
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
    revision++;
    cancelPaint?.();
    painted = false;
    cancelFocus();
    observer?.disconnect();
    overlay = null;
  }
  function update() {
    refresh?.();
  }
  function cancelFocus() {
    if (!focusRequest) return;
    focusRequest.events.abort();
    clearTimeout(focusRequest.retry);
    focusRequest = undefined;
  }
  function focus() {
    cancelFocus();
    if (!target || covered || overlay || document.hidden) return;
    // WebView2 also blurs when the native control takes focus. Cancel only
    // pending work, never move focus back or release the control on blur.
    const events = new AbortController();
    focusRequest = { events, expires: performance.now() + 300, ready: true };
    const { signal } = events;
    window.addEventListener("blur", cancelFocus, { signal });
    for (const event of [
      "focusin",
      "pointerdown",
      "keydown",
      "visibilitychange",
    ])
      window.addEventListener(event, cancelFocus, { capture: true, signal });
    update();
  }
  function checkFocus(
    request: FocusRequest,
    result: number | ArrayBuffer | FocusResult,
  ) {
    if (request !== focusRequest) return;
    // A connected control may still be activating its input window. Allow
    // one retry, only on a confirmed miss and while the same intent is live.
    if (
      typeof result === "object" &&
      "focused" in result &&
      result.state === 1 &&
      !result.focused &&
      request.retry === undefined &&
      performance.now() + retryDelay < request.expires
    ) {
      request.retry = window.setTimeout(() => {
        request.ready = true;
        update();
      }, retryDelay);
    } else cancelFocus();
  }
  let retiring: typeof target;
  let closing: Promise<void> | undefined;
  function close(): Promise<void> {
    if (closing) return closing;
    retiring ??= target;
    target = undefined;
    detachOverlay();
    clearPreview();
    clearTimeout(timer);
    refresh = undefined;
    if (!retiring) return Promise.resolve();
    closing = invoke<void>("rdp_close", { target: retiring })
      .then(() => {
        retiring = undefined;
      })
      .finally(() => {
        closing = undefined;
      });
    return closing;
  }
  async function start(
    attempt: number,
    c: Extract<Config, { kind: "RDP" }>,
    secret: string | null,
    status: (v: number, error?: string) => void,
    saved?: { id: number; version: number },
  ) {
    if (retiring) await close();
    const dest: [number, number] = [id, attempt];
    cancelFocus();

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
      const version = revision;
      if (
        focusRequest &&
        (!view.rect[2] ||
          !view.rect[3] ||
          performance.now() >= focusRequest.expires)
      )
        cancelFocus();
      const focusNow = focusRequest?.ready ? focusRequest : undefined;
      if (!poll && last === key && !focusNow) return;
      if (focusNow) focusNow.ready = false;
      last = key;
      clearTimeout(timer);
      checking = true;
      try {
        const result = await invoke<number | ArrayBuffer | FocusResult>(
          "rdp_view",
          {
            target: dest,
            ...view,
            ...(focusNow ? { focus: true } : {}),
          },
        );
        if (target !== dest) return;
        if (focusNow) checkFocus(focusNow, result);
        // A hide may finish after the user dismisses the dialog. Retain the
        // canvas until the matching live placement has actually completed.
        if (version === revision && overlay !== "modal" && !view.modal)
          clearPreview();
        if (view.modal && version === revision && overlay === "modal") {
          try {
            if (result instanceof ArrayBuffer) showPreview(result);
            await afterPaint();
          } catch {
            // A failed canvas allocation must not tear down a live connection.
            clearPreview();
          }
          if (target !== dest) return;
          if (version === revision) {
            painted = true;
            dirty = true;
          }
        }
        if (version !== revision) last = "";
        const value =
          typeof result === "number"
            ? result
            : result instanceof ArrayBuffer
              ? new DataView(result).getInt32(0, true)
              : result.state;
        if (value === 1) {
          if (!online) status(value);
          online = true;
        } else if (
          value < 0 ||
          (value === 0 && (online || performance.now() - started > 1800)) ||
          (!online && performance.now() - started > 60000)
        ) {
          try {
            await close();
          } catch (cleanup) {
            status(0, String(cleanup));
            return;
          }
          status(
            0,
            online
              ? ""
              : "远程桌面未能建立连接，请检查地址、凭据和远程桌面服务。",
          );
        }
      } catch (e) {
        if (target === dest) {
          try {
            await close();
          } catch (cleanup) {
            status(0, String(cleanup));
            return;
          }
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
    focus,
    close,
    update,
    cover(value: boolean, menu: Overlay = null) {
      covered = value;
      if (covered) {
        cancelFocus();
        clearPreview();
      }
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
