import { readKeys, readCommands } from "./keys";
import { invoke } from "@tauri-apps/api/core";
import { computed, nextTick, reactive, ref, watch, watchEffect } from "vue";
import {
  colors,
  typography,
  timingMs,
} from "../../ShellMind-MVP/05-Spec/tokens.json";

export const colorNames = {
  background: "背景",
  foreground: "默认文字",
  date: "日期与时间",
  alert: "告警",
  keyword: "字段、视图与网址",
  info: "信息、IP 与双机",
  cursor: "游标",
};
export type Color = keyof typeof colorNames;
export type Scheme = Record<Color, string> & { name: string };
export const presets: Scheme[] = [
  {
    name: "亮色",
    background: "#F8F7F2",
    foreground: "#494536",
    date: "#074E1B",
    alert: "#FF5555",
    keyword: "#C15F3C",
    info: "#B77A22",
    cursor: "#A54726",
  },
  {
    name: "暗色",
    background: "#1D2024",
    foreground: "#E7E4D9",
    date: "#89CE9A",
    alert: "#FF8181",
    keyword: "#F49D77",
    info: "#E9BD71",
    cursor: "#F49D77",
  },
];
const storageKey = "shellmind.appearance.v1";
export const defaults = {
  font: "Cascadia Mono",
  weight: 400,
  size: 14,
  letter: 0,
  line: 4,
  x: 12,
  y: 8,
  shape: "block" as "bar" | "block" | "underline",
  blink: true,
  period: 1000,
};
export const limits = {
  size: [10, 36, 1],
  letter: [0, 8, 1],
  line: [0, 20, 1],
  x: [0, 48, 1],
  y: [0, 48, 1],
  period: [400, 2400, 100],
} as const;
export const weights = [300, 400, 500, 600, 700, 800, 900];
export const shapes = {
  block: "块",
  bar: "竖线",
  underline: "下划线",
} as const;
export const colorKeys = Object.keys(colorNames) as Color[];
export const validColor = (v: unknown): v is string =>
  typeof v === "string" && /^#[\da-f]{6}$/i.test(v);
export const validFont = (v: unknown): v is string =>
  typeof v === "string" && /^[\p{L}\p{M}\p{N} _.,()+&'-]{1,80}$/u.test(v);
export function readAppearance(raw: string | null) {
  try {
    return parseAppearance(raw);
  } catch {
    return parseAppearance(null);
  }
}
function parseAppearance(raw: string | null) {
  const state = {
    ...defaults,
    bindings: readKeys(null),
    commands: readCommands(null),
    hideCommands: false,
    schemes: presets.map((s) => ({ ...s })),
    selected: 0,
  };
  if (raw === null) return state;
  const data = JSON.parse(raw);
  if (!data || typeof data !== "object" || Array.isArray(data))
    throw new Error("设置数据损坏");
  state.bindings = readKeys(data.bindings);
  state.commands = readCommands(data.commands);
  state.hideCommands = data.hideCommands === true;
  if (validFont(data.font)) state.font = data.font;
  if (weights.includes(data.weight)) state.weight = data.weight;
  if (typeof data.blink === "boolean") state.blink = data.blink;
  if (Object.hasOwn(shapes, data.shape)) state.shape = data.shape;
  for (const key of Object.keys(limits) as (keyof typeof limits)[]) {
    const [min, max] = limits[key];
    if (Number.isInteger(data[key]) && data[key] >= min && data[key] <= max)
      state[key] = data[key];
  }
  if (
    Array.isArray(data.schemes) &&
    data.schemes.length >= 2 &&
    data.schemes.every(
      (s: Scheme) =>
        s &&
        typeof s.name === "string" &&
        s.name.trim() &&
        colorKeys.every((k) => validColor(s[k])),
    )
  ) {
    state.schemes = data.schemes;
    if (Number.isInteger(data.selected) && state.schemes[data.selected])
      state.selected = data.selected;
  }
  return state;
}
export const storageError = ref("");
export const prefs = reactive(readAppearance(null));
export const scheme = computed(() => prefs.schemes[prefs.selected]);
export const fontFamily = computed(() =>
  [...new Set([prefs.font, ...typography.terminal])]
    .map((f) => (f === "monospace" ? f : '"' + f + '"'))
    .join(", "),
);
// xterm scales the measured glyph height. Measure the same font so that
// the spacing control and preview can both express the extra space in px.
export const fontHeight = computed(() => {
  if (typeof OffscreenCanvas !== "undefined") {
    const ctx = new OffscreenCanvas(1, 1).getContext("2d");
    if (ctx) {
      ctx.font = prefs.size + "px " + fontFamily.value;
      const m = ctx.measureText("W");
      const height = m.fontBoundingBoxAscent + m.fontBoundingBoxDescent;
      if (height > 0) return height;
    }
  }
  return prefs.size + 3;
});
export const dark = computed(() => {
  const v = parseInt(scheme.value.background.slice(1), 16);
  return (v >> 16) * 299 + ((v >> 8) & 255) * 587 + (v & 255) * 114 < 135000;
});
export function addScheme(name: string) {
  const label = name.trim();
  if (!label || label.length > 32) throw "请输入 1 到 32 个字符的方案名称";
  if (prefs.schemes.some((s) => s.name === label)) throw "已有同名配色方案";
  prefs.schemes.push({ ...scheme.value, name: label });
  return prefs.schemes.length - 1;
}
export function updateColor(key: Color, color: string) {
  if (!validColor(color)) return;
  if (prefs.selected < presets.length && key !== "cursor") {
    const base = scheme.value.name + "副本";
    let name = base,
      i = 2;
    while (prefs.schemes.some((s) => s.name === name)) name = base + " " + i++;
    prefs.selected = addScheme(name);
  }
  scheme.value[key] = color.toUpperCase();
}
export function resetAppearance() {
  Object.assign(prefs, defaults);
  prefs.selected = 0;
  presets.forEach((s, i) => (prefs.schemes[i] = { ...s }));
}
const night = {
  paper: "#232529",
  side: "#1C1E21",
  white: "#292C30",
  ink: "#F2EFE8",
  muted: "#BCBBB7",
  line: "#3B3E42",
  accent: "#F39A76",
  brand: "#EB8D67",
  selected: "#51372F",
  hover: "#373A3E",
  border: "#53565A",
  thumb: "#727477",
  red: "#FF8585",
  warn: "#EFBD73",
  warnBg: "#483622",
  disabled: "#34363B",
  disabledInk: "#94969B",
  green: "#83CB9F",
};
let saving = Promise.resolve();
let pending: string | undefined;
let readFailed = false;
let retrySave = false;
let importing = false;
let baseline: string | null = null;
let revision = 0;
let warnedRevision = -1;

// Let the user retry a failed write. Repeating exit without further edits
// after seeing the error must also work on permanently read-only storage.
export async function flushForExit() {
  const error = await flushAppearance();
  if (error && revision > 0 && warnedRevision !== revision) {
    warnedRevision = revision;
    throw error + " 再次退出将放弃未保存的更改。";
  }
}

function restoreSnapshot(raw: string) {
  try {
    Object.assign(prefs, parseAppearance(raw));
    return true;
  } catch {
    /* Preserve the original data for recovery. */
  }
  readFailed = true;
  storageError.value = "设置数据损坏，已保留原始内容。当前更改仅本次有效。";
  return false;
}
export async function flushAppearance() {
  // A change and an exit/relocation request can occur in the same Vue tick.
  await nextTick();
  await saving;
  if (retrySave) {
    queueSave();
    await saving;
  }
  return readFailed || retrySave ? storageError.value : "";
}

export async function restoreAppearance() {
  storageError.value = "";
  readFailed = retrySave = importing = false;
  revision = 0;
  warnedRevision = -1;
  let json: string | null;
  try {
    json = await invoke<string | null>("load_appearance");
  } catch {
    // Never replace an unreadable repository's custom palettes with defaults.
    readFailed = true;
    storageError.value = "设置读取失败，当前更改仅本次有效。请检查仓库并重启。";
    return;
  }
  baseline = json;
  if (json !== null) {
    restoreSnapshot(json);
    return;
  }
  try {
    const legacy = localStorage.getItem(storageKey);
    if (legacy === null || !restoreSnapshot(legacy)) return;
    revision++;
    importing = true;
    queueSave();
    await saving;
  } catch {
    storageError.value = "无法访问旧版外观设置。";
  }
}

// Keep at most one pending snapshot while dragging a slider. Older writes
// cannot finish after a newer write and roll the next launch back.
async function savePending() {
  while (pending) {
    const json = pending;
    pending = undefined;
    try {
      await invoke("save_appearance", { json, expected: baseline });
      baseline = json;
      retrySave = false;
      storageError.value = "";
    } catch (e) {
      if (e === "设置已由其他窗口修改，请重新打开应用") {
        readFailed = true;
        retrySave = false;
        pending = undefined;
        storageError.value = e;
        return;
      }
      retrySave = true;
      storageError.value = "无法保存设置，当前更改仅本次有效。";
      continue;
    }
    if (importing) {
      importing = false;
      try {
        localStorage.removeItem(storageKey);
      } catch {
        // The repository already owns this snapshot. Cleanup is optional.
      }
    }
  }
}
function queueSave() {
  if (readFailed) return;
  if (!pending) saving = saving.then(savePending);
  pending = JSON.stringify(prefs);
}
export function installAppearance() {
  watch(prefs, () => {
    revision++;
    queueSave();
  });
  watchEffect(() => {
    const root = document.documentElement;
    root.classList.toggle("dark", dark.value);
    root.style.setProperty("--selection-duration", timingMs.selection + "ms");
    const palette = { ...colors, ...(dark.value ? night : {}) };
    for (const [k, v] of Object.entries(palette))
      root.style.setProperty("--" + k, v);
    for (const k of colorKeys)
      root.style.setProperty("--term-" + k, scheme.value[k]);
    root.style.setProperty("--term-x", prefs.x + "px");
    root.style.setProperty("--term-y", prefs.y + "px");
    root.style.setProperty("--blink-period", prefs.period + "ms");
  });
}
