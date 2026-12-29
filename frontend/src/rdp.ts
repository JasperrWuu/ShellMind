import { invoke } from "@tauri-apps/api/core";

import type { Config } from "./connections";

// Native child windows sit above WebView2. Hide the control under a menu or dialog.
export function desktop(host: HTMLElement, id: number) {
  let target: [number, number] | undefined;
  let covered = false,
    last = "",
    timer = 0,
    checking = false;
  function bounds(r = host.getBoundingClientRect()) {
    return covered || !r.width || !r.height
      ? [0, 0, 0, 0]
      : [r.left, r.top, r.width, r.height].map((v) =>
          Math.round(v * devicePixelRatio),
        );
  }
  function update() {
    if (!target) return;
    const rect = bounds();
    const key = rect.join(",");
    if (last === key) return;
    last = key;
    void invoke("rdp_view", { target, rect }).catch(() => {
      last = "";
    });
  }
  async function close() {
    const old = target;
    target = undefined;
    clearInterval(timer);
    last = "";
    if (old) await invoke("rdp_close", { target: old });
  }
  async function start(
    attempt: number,
    c: Extract<Config, { kind: "RDP" }>,
    secret: string,
    status: (v: number, error?: string) => void,
  ) {
    const dest: [number, number] = [id, attempt];

    const b = host.getBoundingClientRect();
    await invoke("rdp_open", {
      target: dest,
      config: { ...c, resolution: c.fullscreen ? "auto" : c.resolution },
      secret,
      rect: bounds(b),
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
          rect: bounds(),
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
    cover(value: boolean) {
      covered = value;
      update();
    },
  };
}
