<script setup lang="ts">
import { cardKeys, openCard } from "./cardKeys";
import { onMounted, ref, computed } from "vue";
import { invoke } from "@tauri-apps/api/core";
import SegmentedControl from "./SegmentedControl.vue";
import Keys from "./Keys.vue";
import Icon from "./Icon.vue";
import SelectMenu from "./SelectMenu.vue";
import ColorField from "./ColorField.vue";
import {
  prefs,
  limits,
  weights,
  shapes,
  addScheme,
  presets,
  resetAppearance,
  colorKeys,
  storageError,
  fontFamily,
  fontHeight,
  validFont,
} from "./appearance";
import { previewParts } from "./highlight";

const props = defineProps<{ shortcuts?: boolean }>();
const keyboard = ref(!!props.shortcuts);
const keys = ref<InstanceType<typeof Keys>>();
const emit = defineEmits<{ close: [] }>();
const modal = ref<HTMLDialogElement>();
const panel = ref<HTMLElement>();

const fontList = ref<string[]>([]);
const fontError = ref(false);
const fonts = computed(() =>
  Array.from(
    new Set([prefs.font, "Cascadia Mono", "Consolas", ...fontList.value]),
  ),
);
const weightLabels = ["细体", "常规", "中等", "半粗", "粗体", "特粗", "重体"];
const weightOptions = weights.map((value, i) => ({
  value,
  label: weightLabels[i] + " · " + value,
}));
const schemes = computed(() =>
  prefs.schemes.map(({ name }, value) => ({ label: name, value })),
);
const pending = ref<number | null>(null);
const sample = [
  "2026-01-16 09:48:32  HRP_M  <FW1> display interface brief",
  "Info: local address 192.168.1.1   remote 2001:db8::1",
  "Warning: interface GE0/0/1 offline",
  "[FW1] display configuration",
].map(previewParts);
const controls = {
  size: "字体大小",
  line: "行间距",
  letter: "字符间距",
  x: "左右留白",
  y: "上下留白",
  period: "闪烁周期",
};
type Dimension = keyof typeof limits;
function setNumber(key: Dimension, event: Event) {
  const input = event.target as HTMLInputElement;
  const [min, max, step] = limits[key];
  if (Number.isFinite(input.valueAsNumber))
    prefs[key] = Math.max(
      min,
      Math.min(max, Math.round(input.valueAsNumber / step) * step),
    );
  input.value = String(prefs[key]);
}
function remove() {
  if (pending.value !== prefs.selected) {
    pending.value = prefs.selected;
    return;
  }
  if (prefs.selected >= presets.length) prefs.schemes.splice(prefs.selected, 1);
  prefs.selected = 0;
  pending.value = null;
}
onMounted(async () => {
  openCard(modal.value);
  try {
    const names = await invoke<string[]>("local_fonts");
    fontList.value = names.filter(validFont);
    fontError.value = !fontList.value.length;
  } catch {
    fontError.value = true;
  }
});
</script>
<template>
  <dialog
    tabindex="-1"
    autofocus
    @keydown="cardKeys"
    ref="modal"
    class="appearance"
    :aria-label="keyboard ? '快捷键设置' : '外观设置'"
    @cancel.prevent="emit('close')"
  >
    <div class="rail-settings">
      <div class="rail-title"><Icon name="Settings" />设置</div>
      <button
        :class="{ 'active-page': !keyboard }"
        :aria-current="!keyboard ? 'page' : undefined"
        @click="
          keyboard = false;
          panel?.scrollTo(0, 0);
        "
      >
        <svg
          width="18"
          height="18"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.7"
        >
          <path
            d="M12 22a10 10 0 1 1 10-10c0 2.4-1.8 4-4.2 4H15a1.9 1.9 0 0 0-1.5 3.1A1.8 1.8 0 0 1 12 22Z"
          />
          <circle cx="7" cy="12" r="1" />
          <circle cx="10" cy="7.5" r="1" />
          <circle cx="15.5" cy="8" r="1" />
        </svg>
        外观
      </button>
      <button
        :class="{ 'active-page': keyboard }"
        :aria-current="keyboard ? 'page' : undefined"
        @click="keyboard = true"
      >
        <Icon name="Keyboard" />快捷键
      </button>
      <button
        v-if="keyboard"
        class="reset"
        aria-label="恢复默认快捷键"
        @click="keys?.reset()"
      >
        <Icon name="RotateCw" />恢复默认
      </button>
      <button
        v-else
        class="reset"
        aria-label="恢复默认外观，保留自定义配色方案"
        @click="
          resetAppearance();
          pending = null;
        "
      >
        <Icon name="RotateCw" />恢复默认
      </button>
    </div>
    <div class="settings-main">
      <div class="heading">
        <h2>{{ keyboard ? "快捷键" : "外观" }}</h2>
        <button aria-label="关闭设置" @click="emit('close')">
          <Icon name="X" />
        </button>
      </div>
      <Keys v-if="keyboard" ref="keys" /><template v-else
        ><div
          class="sample"
          aria-label="终端预览"
          :style="{
            fontFamily,
            fontSize: prefs.size + 'px',
            fontWeight: prefs.weight,
            letterSpacing: prefs.letter + 'px',
            lineHeight: fontHeight + prefs.line + 'px',
            padding: prefs.y + 'px ' + prefs.x + 'px',
          }"
        >
          <div v-for="(line, index) in sample" :key="index">
            <span
              v-for="(part, i) in line"
              :key="i"
              :style="{ color: 'var(--term-' + part.kind + ')' }"
              >{{ part.text }}</span><span
              v-if="index === sample.length - 1"
              class="caret"
              :class="[prefs.shape, { blink: prefs.blink }]"
            />
          </div>
        </div>
        <div v-if="storageError" role="alert">{{ storageError }}</div>
        <div ref="panel" class="prefs">
          <div class="scheme-row">
            <h3>配色方案</h3>
            <button
              v-if="prefs.selected >= presets.length"
              class="remove"
              :class="{ confirming: pending === prefs.selected }"
              :aria-label="
                pending === prefs.selected ? '确认删除' : '删除当前方案'
              "
              @blur="pending = null"
              @keydown.esc.stop.prevent="pending = null"
              @click="remove"
            >
              <Icon name="Trash2" />{{
                pending === prefs.selected ? "确认删除" : ""
              }}
            </button>
            <SelectMenu
              inline
              label="配色方案"
              v-model="prefs.selected"
              :options="schemes"
              :create="{ noun: '配色方案', copy: true, submit: addScheme }"
              @open="pending = null"
            />
          </div>
          <div class="palette">
            <ColorField
              v-for="key in colorKeys.filter((k) => k !== 'cursor')"
              :key="key"
              :field="key"
            />
          </div>
          <div class="hint">
            {{
              prefs.selected < presets.length
                ? "编辑预设颜色会自动创建副本。"
                : "更改会自动保存到当前方案。"
            }}
          </div>
          <h3>字体与间距</h3>
          <div class="row">
            <span>终端字体</span
            ><SelectMenu
              inline
              searchable
              label="字体"
              v-model="prefs.font"
              :options="fonts"
            />
          </div>
          <div class="hint" v-if="fontError">
            本机字体列表不可用，已保留默认字体。
          </div>
          <div class="row">
            <span>字体粗细</span
            ><SelectMenu
              inline
              label="字体粗细"
              v-model="prefs.weight"
              :options="weightOptions"
            />
          </div>
          <template v-for="(label, key) in controls" :key="key">
            <template v-if="key === 'period'">
              <h3>游标</h3>
              <div class="row">
                <span>游标颜色</span><ColorField field="cursor" />
              </div>
              <div class="row">
                <span>游标外观</span>
                <SegmentedControl
                  v-model="prefs.shape"
                  label="游标外观"
                  :options="shapes"
                >
                  <template #icon="{ value }"
                    ><span :class="['caret', value]"
                  /></template>
                </SegmentedControl>
              </div>
              <div class="row">
                <span>游标闪烁</span
                ><button
                  class="switch"
                  aria-label="游标闪烁"
                  role="switch"
                  :aria-checked="prefs.blink"
                  @click="prefs.blink = !prefs.blink"
                ></button>
              </div>
            </template>
            <div
              class="row"
              :class="{ inactive: key === 'period' && !prefs.blink }"
            >
              <span>{{ label }}</span>
              <div class="measure">
                <input
                  type="range"
                  :aria-label="label"
                  :aria-valuetext="
                    prefs[key] + (key === 'period' ? ' 毫秒' : ' 像素')
                  "
                  :style="{
                    '--fill':
                      ((prefs[key] - limits[key][0]) /
                        (limits[key][1] - limits[key][0])) *
                        100 +
                      '%',
                  }"
                  :disabled="key === 'period' && !prefs.blink"
                  :min="limits[key][0]"
                  :max="limits[key][1]"
                  :step="limits[key][2]"
                  v-model.number="prefs[key]"
                />
                <div class="value">
                  <input
                    type="number"
                    :aria-label="label + '数值'"
                    :disabled="key === 'period' && !prefs.blink"
                    :min="limits[key][0]"
                    :max="limits[key][1]"
                    :step="limits[key][2]"
                    :value="prefs[key]"
                    @change="setNumber(key, $event)"
                    @keydown.enter.prevent="
                      ($event.target as HTMLInputElement).blur()
                    "
                  />{{ key === "period" ? "ms" : "px" }}
                </div>
              </div>
            </div>
          </template>
        </div>
      </template>
    </div>
  </dialog>
</template>
<style scoped>
.appearance[open] {
  display: grid;
  grid-template-columns: clamp(145px, 21vw, 184px) minmax(0, 1fr);
  width: min(874px, 94vw);
  height: min(730px, 91vh);
  padding: 0;
  overflow: hidden;
  box-shadow: 0 16px 60px #22190b30;
  border-color: var(--line);
}
.rail-settings {
  background: var(--side);
  border-right: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  padding: 0 12px 14px;
  gap: 2px;
}
.rail-title {
  font-size: 15px;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 12px;
  height: 64px;
}
.rail-settings button {
  justify-content: flex-start;
  height: 34px;
  padding: 0 12px;
}
.active-page,
.active-page:hover:enabled {
  background: var(--selected);
  color: var(--accent);
  font-weight: 600;
}
.reset {
  margin-top: auto;
  color: var(--muted);
  font-size: 13px;
}
.settings-main {
  display: flex;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
}
.heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 64px;
  padding: 0 16px 0 28px;
}
.heading h2 {
  margin: 0;
  font-size: 19px;
  font-weight: 600;
}
.heading button,
.remove {
  color: var(--muted);
}
.sample {
  margin: 0 28px 6px;
  border: 1px solid var(--line);
  background: var(--term-background);
  border-radius: 8px;
  overflow: auto;
  white-space: pre;
  flex: none;
  max-height: min(24vh, 176px);
  user-select: text;
}
.caret {
  display: inline-block;
  vertical-align: -0.15em;
  width: 0.6em;
  height: 1.1em;
  background: var(--term-cursor);
  margin-left: 0.5ch;
}
.caret.bar {
  width: 2px;
}
.caret.underline {
  height: 2px;
}
.caret.blink {
  animation: cursor-blink var(--blink-period) steps(1) infinite;
}
@keyframes cursor-blink {
  50% {
    opacity: 0;
  }
}
.prefs {
  position: relative;
  overflow: auto;
  min-height: 0;
  padding: 0 16px 18px 28px;
  scrollbar-gutter: stable;
  overscroll-behavior: contain;
}
h3 {
  font-size: 15px;
  line-height: 22px;
  font-weight: 600;
  margin: 24px 0 8px;
}
.scheme-row,
.row {
  display: flex;
  align-items: center;
  gap: 10px;
}
.scheme-row {
  margin: 14px 0 18px;
}
.scheme-row h3,
.row > span {
  margin: 0 auto 0 0;
}
.remove {
  flex: none;
  gap: 6px;
  color: var(--red);
  font-size: 13px;
  white-space: nowrap;
}
.remove.confirming {
  padding: 0 10px;
  background: color-mix(in srgb, var(--red) 9%, transparent);
}
.remove:hover:enabled {
  background: color-mix(in srgb, var(--red) 15%, transparent);
}
.picker,
.measure,
.segments {
  width: min(244px, 58%);
}
.palette {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 16px;
}
.hint {
  font-size: 12px;
  color: var(--muted);
  margin: 12px 0 0;
}
.row {
  min-height: 52px;
  border-bottom: 1px solid var(--line);
}
.measure,
.value {
  display: flex;
  align-items: center;
}
.measure {
  gap: 14px;
}
.value {
  border: 1px solid var(--border);
  border-radius: 5px;
  color: var(--muted);
  font-size: 12px;
  gap: 3px;
  height: 30px;
  padding: 0 7px;
}
.value input {
  width: 38px;
  text-align: right;
  color: var(--ink);
  font-size: 13px;
  appearance: textfield;
  padding: 0;
  outline: 0;
}
.value:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--selected);
}
.value input::-webkit-inner-spin-button {
  appearance: none;
}
input[type="range"] {
  appearance: none;
  height: 30px;
  border-radius: 5px;
  min-width: 0;
  flex: 1;
  margin: 0;
  padding: 0;
  cursor: pointer;
}
input[type="range"]::-webkit-slider-runnable-track {
  height: 4px;
  border-radius: 2px;
  background: linear-gradient(
    to right,
    var(--accent) var(--fill),
    var(--line) var(--fill)
  );
}
input[type="range"]::-webkit-slider-thumb {
  appearance: none;
  width: 14px;
  height: 14px;
  margin-top: -5px;
  border-radius: 50%;
  background: var(--accent);
}
input[type="range"]:hover:enabled::-webkit-slider-thumb {
  box-shadow: 0 0 0 3px var(--selected);
}
.inactive input {
  cursor: default;
}
.segments .caret {
  margin: 0;
  background: currentColor;
}
.switch {
  position: relative;
  width: 34px;
  height: 20px;
  border-radius: 14px;
  background: var(--border);
}
.switch:before {
  content: "";
  width: 16px;
  height: 16px;
  position: absolute;
  left: 2px;
  background: #fff;
  border-radius: 50%;
  box-shadow: 0 1px 3px #0002;
  transition: transform var(--selection-motion);
}
.switch[aria-checked="true"] {
  background: var(--accent);
}
.switch[aria-checked="true"]:before {
  transform: translateX(14px);
}
.switch:hover:enabled {
  background: var(--muted);
}
.switch[aria-checked="true"]:hover:enabled {
  background: var(--brand);
}
.inactive {
  opacity: 0.56;
}
@media (prefers-reduced-motion: reduce) {
  .switch:before {
    transition: none;
  }
}
@media (max-width: 840px) {
  .palette {
    gap: 12px 6px;
  }
  .heading {
    padding-left: 18px;
  }
  .sample {
    margin-inline: 18px;
  }
  .prefs {
    padding-inline: 18px 6px;
  }
}
</style>
