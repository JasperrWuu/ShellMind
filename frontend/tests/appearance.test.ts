// @vitest-environment jsdom
import { it, expect, afterEach, vi } from "vitest";
import { effectScope, nextTick } from "vue";
import {
  addScheme,
  installAppearance,
  flushAppearance,
  flushForExit,
  restoreAppearance,
  storageError,
  prefs,
  presets,
  readAppearance,
  resetAppearance,
  scheme,
  updateColor,
} from "../src/appearance";
import type { Terminal } from "@xterm/xterm";
import { highlightTerminal, matches, previewParts } from "../src/highlight";

import { invoke } from "@tauri-apps/api/core";
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue(null),
}));

it("migrates legacy appearance only after the repository accepts it", async () => {
  const removeItem = vi.fn();
  vi.stubGlobal("localStorage", {
    getItem: () => JSON.stringify({ size: 19 }),
    removeItem,
  });
  await restoreAppearance();
  expect(prefs.size).toBe(19);
  expect(invoke).toHaveBeenCalledWith("save_appearance", {
    expected: null,
    json: JSON.stringify(prefs),
  });
  expect(removeItem).toHaveBeenCalledWith("shellmind.appearance.v1");
  vi.mocked(invoke).mockResolvedValueOnce(JSON.stringify({ size: 24 }));
  await restoreAppearance();
  expect(prefs.size).toBe(24);
  expect(removeItem).toHaveBeenCalledOnce();
});
afterEach(() => {
  Object.assign(prefs, readAppearance(null));
  vi.unstubAllGlobals();
});

it("keeps legacy data after a failed import and retries before relocation", async () => {
  const removeItem = vi.fn();
  vi.stubGlobal("localStorage", {
    getItem: () => JSON.stringify({ size: 23 }),
    removeItem,
  });
  vi.mocked(invoke).mockResolvedValueOnce(null).mockRejectedValueOnce("busy");
  await restoreAppearance();
  expect(removeItem).not.toHaveBeenCalled();
  expect(storageError.value).toContain("无法保存");
  expect(await flushAppearance()).toBe("");
  expect(removeItem).toHaveBeenCalledWith("shellmind.appearance.v1");
  expect(invoke).toHaveBeenLastCalledWith("save_appearance", {
    expected: null,
    json: JSON.stringify(prefs),
  });
  expect(prefs.size).toBe(23);
});

it("does not block repository relocation when only legacy WebView storage is unavailable", async () => {
  vi.stubGlobal("localStorage", {
    getItem: () => {
      throw new Error("unavailable");
    },
  });
  await restoreAppearance();
  expect(storageError.value).toContain("旧版");
  expect(await flushAppearance()).toBe("");
  vi.mocked(invoke).mockResolvedValueOnce("{}");
  await restoreAppearance();
});

it("does not overwrite existing palettes after a repository read error", async () => {
  vi.mocked(invoke).mockRejectedValueOnce("busy");
  await restoreAppearance();
  const scope = effectScope();
  scope.run(installAppearance);
  try {
    const count = vi.mocked(invoke).mock.calls.length;
    prefs.size = 17;
    expect(await flushAppearance()).toContain("读取失败");
    expect(vi.mocked(invoke).mock.calls).toHaveLength(count);
  } finally {
    scope.stop();
    vi.mocked(invoke).mockResolvedValueOnce("{}");
    await restoreAppearance();
  }
});

it("flushes only the newest slider value behind an in-flight save", async () => {
  const scope = effectScope();
  scope.run(installAppearance);
  const writes = vi.mocked(invoke);
  const count = writes.mock.calls.length;
  let finish!: () => void;
  writes.mockReturnValueOnce(
    new Promise<void>((resolve) => (finish = resolve)),
  );
  try {
    prefs.size = 15;
    await nextTick();
    await nextTick();
    prefs.size = 16;
    await nextTick();
    prefs.size = 17;
    const done = flushAppearance();
    expect(writes.mock.calls).toHaveLength(count + 1);
    finish();
    expect(await done).toBe("");
    expect(writes.mock.calls).toHaveLength(count + 2);
    expect(invoke).toHaveBeenLastCalledWith("save_appearance", {
      expected: (writes.mock.calls[count][1] as { json: string }).json,
      json: JSON.stringify(prefs),
    });
  } finally {
    finish();
    scope.stop();
  }
});

it("preserves the light palette and a named copy across restarts and resets", async () => {
  const scope = effectScope();
  scope.run(installAppearance);
  try {
    expect(scheme.value).toMatchObject({
      background: "#F8F7F2",
      foreground: "#494536",
      date: "#074E1B",
      alert: "#FF5555",
      keyword: "#C15F3C",
      info: "#B77A22",
    });
    prefs.selected = 1;
    prefs.selected = addScheme("  夜班  ");
    updateColor("alert", "#ed89a2");
    Object.assign(prefs, {
      font: "等线",
      size: 18,
      weight: 600,
      x: 20,
      y: 4,
      line: 5,
      letter: 1,
      shape: "underline",
      blink: false,
      period: 600,
    });
    await nextTick();
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    await flushAppearance();
    const [cmd, args] = vi.mocked(invoke).mock.calls.at(-1)!;
    expect(cmd).toBe("save_appearance");
    const saved = readAppearance((args as { json: string }).json);
    expect(saved).toEqual(prefs);
    expect(saved.schemes[2]).toEqual({
      ...presets[1],
      name: "夜班",
      alert: "#ED89A2",
    });
    expect(() => addScheme("夜班")).toThrow();
    resetAppearance();
    await nextTick();
    expect(prefs.schemes[2]).toEqual(saved.schemes[2]);
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    updateColor("background", "#eeeccc");
    expect(prefs.selected).toBe(3);
    expect(prefs.schemes[0].background).toBe("#F8F7F2");
  } finally {
    scope.stop();
  }
});
it("recovers from invalid appearance storage", () => {
  expect(readAppearance("{")).toEqual(readAppearance(null));
  expect(
    readAppearance(
      JSON.stringify({
        font: "invalid[",
        weight: 35,
        shape: "other",
        size: -1,
        x: 900,
        selected: 3,
        schemes: [{}, {}],
      }),
    ),
  ).toEqual(readAppearance(null));
});
function colored(line: string) {
  return matches(line).map((m) => [line.slice(m.start, m.end), m.kind]);
}
it("keeps URL, time and address tokens distinct and preserves the original text", () => {
  const line =
    "Info: 2026-1-16 09:48:32.005 HRP_M HRP_S <FW1> display interface brief [FW1] 192.168.1.1:22 2001:db8::1 Warning offline ERROR Error https://example.org/api?ip=10.0.0.1&n=2";
  expect(
    previewParts(line)
      .map((x) => x.text)
      .join(""),
  ).toBe(line);
  expect(colored(line)).toEqual([
    ["Info", "info"],
    ["2026-1-16", "date"],
    ["09:48:32.005", "date"],
    ["HRP_M", "info"],
    ["HRP_S", "info"],
    ["<FW1>", "keyword"],
    ["display", "keyword"],
    ["interface", "keyword"],
    ["brief", "keyword"],
    ["[FW1]", "keyword"],
    ["192.168.1.1", "info"],
    ["2001:db8::1", "info"],
    ["Warning", "alert"],
    ["offline", "alert"],
    ["ERROR", "alert"],
    ["Error", "alert"],
    ["https://example.org/api?ip=10.0.0.1&n=2", "keyword"],
  ]);
});
it("recognizes IPv4, compressed and full IPv6, and rejects incomplete addresses", () => {
  for (const ip of [
    "0.0.0.0",
    "255.255.255.255",
    "::",
    "::1",
    "fe80::ac00",
    "2001:db8:0:0:8:800:200c:417a",
    "2001:db8::",
    "::ffff:192.0.2.128",
    "1:2:3:4:5:6:7:8",
  ])
    expect(colored(ip)).toEqual([[ip, "info"]]);
  for (const ip of [
    "256.0.0.0",
    "10.4.5.6.7",
    "not10.1.1.1",
    "fe80::a::1",
    "::ffff:999.0.2.1",
    "2001:db8:abcd",
    "ab:cd:ef:01:02:03",
    "1:2:3:4:5:6:7:8:9",
    ":::",
  ])
    expect(colored(ip)).toEqual([]);
});

it("highlights wrapped text, skips ANSI colors and clears stale ranges on redraw and disposal", async () => {
  const highlights = new Map<string, Set<StaticRange>>();
  vi.stubGlobal("CSS", { highlights });
  vi.stubGlobal("Highlight", Set);
  const element = document.createElement("div");
  element.innerHTML =
    '<div class="xterm-rows"><div><span>War</span></div><div><span>ning 10.0.0.1 </span><span class="xterm-fg-4">Error</span><span style="color:blue"> offline</span></div></div>';
  let wrap = true;
  const buffer = {
    active: {
      viewportY: 0,
      getLine: (i: number) => ({ isWrapped: wrap && i === 1 }),
    },
  };
  const dispose = highlightTerminal({ element, buffer } as unknown as Terminal);
  const alert = highlights.get("shell-alert")!;
  const info = highlights.get("shell-info")!;
  expect(alert.size).toBe(2);
  expect(info.size).toBe(1);
  expect(element.textContent).toBe("Warning 10.0.0.1 Error offline");
  element.querySelector("span")!.textContent = "Test";
  await Promise.resolve();
  expect(alert.size).toBe(0);
  expect(info.size).toBe(1);
  element.querySelector("span")!.firstChild!.nodeValue = "War";
  await Promise.resolve();
  expect(alert.size).toBe(2);
  wrap = false;
  element.querySelectorAll("span")[1].textContent = "ning 10.0.0.2 ";
  await Promise.resolve();
  expect(alert.size).toBe(0);
  expect(info.size).toBe(1);
  dispose!();
  expect(info.size).toBe(0);
});

it.each(["{bad", "null", "[]", ""])(
  "protects damaged snapshots %j",
  async (raw) => {
    const removeItem = vi.fn();
    vi.stubGlobal("localStorage", { getItem: () => raw, removeItem });
    for (const value of [null, raw]) {
      vi.mocked(invoke).mockClear().mockResolvedValueOnce(value);
      await restoreAppearance();
      expect(await flushAppearance()).toContain("损坏");
      expect(removeItem).not.toHaveBeenCalled();
      expect(invoke).toHaveBeenCalledTimes(1);
    }
    vi.mocked(invoke).mockResolvedValueOnce("{}");
    await restoreAppearance();
  },
);

it("preserves a newer window's settings and warns once per unsaved revision at exit", async () => {
  const scope = effectScope();
  const conflict = "设置已由其他窗口修改，请重新打开应用";
  vi.mocked(invoke)
    .mockClear()
    .mockResolvedValueOnce("{}")
    .mockRejectedValueOnce(conflict);
  await restoreAppearance();
  scope.run(installAppearance);
  try {
    prefs.size = 23;
    await expect(flushForExit()).rejects.toContain(conflict);
    expect(invoke).toHaveBeenLastCalledWith("save_appearance", {
      expected: "{}",
      json: JSON.stringify(prefs),
    });
    await expect(flushForExit()).resolves.toBeUndefined();
    prefs.size = 24;
    await expect(flushForExit()).rejects.toContain(conflict);
    expect(invoke).toHaveBeenCalledTimes(2);
  } finally {
    scope.stop();
    vi.mocked(invoke).mockResolvedValueOnce("{}");
    await restoreAppearance();
  }
});
