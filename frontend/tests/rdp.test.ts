// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { desktop } from "../src/rdp";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue(1),
}));

it("keeps the RDP pane at full size and only excludes the search results", async () => {
  let resize!: () => void;
  const disconnect = vi.fn();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        resize = callback;
      }
      observe = vi.fn();
      disconnect = disconnect;
    },
  );
  vi.stubGlobal("devicePixelRatio", 1.5);
  const host = document.createElement("div");
  host.getBoundingClientRect = () => new DOMRect(258, 78, 800, 600);
  const results = document.createElement("div");
  results.getBoundingClientRect = () => new DOMRect(300, 42, 460, 160);
  const rdp = desktop(host, 9);
  const rect = [387, 117, 1200, 900];
  const target = [9, 1];
  const saved = { id: 52, version: 3 };
  try {
    await rdp.start(
      1,
      {
        kind: "RDP",
        host: "local",
        port: 3389,
        user: "user",
        resolution: "auto",
        fullscreen: false,
      },
      null,
      vi.fn(),
      saved,
    );
    expect(invoke).toHaveBeenCalledWith(
      "rdp_open",
      expect.objectContaining({ target, rect, secret: null, saved }),
    );
    rdp.cover(false, results);
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target,
      rect,
      clip: [63, -54, 753, 186],
    });
    results.getBoundingClientRect = () => new DOMRect(300, 42, 460, 90);
    resize();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", {
      target,
      rect,
      clip: [63, -54, 753, 81],
    });
    rdp.cover(false);
    expect(disconnect).toHaveBeenCalled();
    expect(invoke).toHaveBeenLastCalledWith("rdp_view", { target, rect });
  } finally {
    await rdp.close();
    vi.unstubAllGlobals();
  }
});
