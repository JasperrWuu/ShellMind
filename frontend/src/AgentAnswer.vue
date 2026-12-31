<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import { parts, type Quote } from "./agent";
import Icon from "./Icon.vue";
import logo from "../../ShellMind-MVP/03-Assets/ShellMind-Cat.svg";
const props = defineProps<{
  answer: string;
  quotes: Quote[];
  locked: boolean;
}>();
const blocks = computed(() => parts(props.answer));
const drafts = defineModel<Record<number, string>>("drafts", {
  required: true,
});
const editing = ref<number>();
const copied = ref<number>();
const failed = ref<number>();
let timer = 0;
onUnmounted(() => clearTimeout(timer));
async function copy(i: number, text: string) {
  try {
    await navigator.clipboard.writeText(text);
    copied.value = i;
    failed.value = undefined;
    clearTimeout(timer);
    timer = window.setTimeout(() => (copied.value = undefined), 2000);
  } catch {
    failed.value = i;
  }
}
function edit(i: number, text: string) {
  if (editing.value === i) editing.value = undefined;
  else {
    drafts.value[i] ??= text;
    editing.value = i;
  }
}
</script>
<template>
  <div class="answer">
    <img :src="logo" alt="ShellMind" width="22" height="22" />
    <template v-for="(block, i) in blocks" :key="i">
      <div v-if="block.code" class="snippet">
        <div
          class="destination"
          v-if="block.target !== undefined && quotes[block.target]"
        >
          <Icon name="SquareTerminal" />S{{ block.target + 1 }} ·
          {{ quotes[block.target].label }}
        </div>
        <textarea
          v-if="editing === i && !locked"
          v-model="drafts[i]"
          aria-label="命令草稿"
          spellcheck="false"
          :rows="Math.min(8, block.text.split('\n').length + 1)"
          @keydown.esc.stop="editing = undefined"
        />
        <pre v-else>{{ drafts[i] ?? block.text }}</pre>
        <div class="tools">
          <button @click="copy(i, drafts[i] ?? block.text)">
            <Icon :name="copied === i ? 'Check' : 'Copy'" />{{
              copied === i ? "已复制" : "复制"
            }}
          </button>
          <button v-if="!locked" @click="edit(i, block.text)">
            <Icon :name="editing === i ? 'Check' : 'Pencil'" />{{
              editing === i ? "完成" : "编辑草稿"
            }}
          </button>
        </div>
        <p v-if="failed === i" role="alert">请选中文字后按 Ctrl+C 复制。</p>
      </div>
      <div v-else class="message">{{ block.text }}</div>
    </template>
  </div>
</template>
<style scoped>
.answer {
  position: relative;
}
img {
  position: absolute;
  left: 0;
  top: 2px;
}
.message {
  white-space: pre-wrap;
  padding-left: 32px;
}
.snippet {
  border: 1px solid #dddacf;
  background: var(--paper);
  border-radius: 7px;
  overflow: hidden;
}
:global(.dark .agent .snippet) {
  border-color: var(--line);
}
.snippet:first-of-type {
  margin-left: 32px;
}
.destination {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--muted);
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
}
.destination :deep(:is(i, svg)) {
  width: 15px;
  height: 15px;
}
.message + .snippet,
.snippet + * {
  margin-top: 14px;
}
pre,
textarea {
  display: block;
  margin: 0;
  padding: 11px 10px;
  width: 100%;
  font:
    13px/1.55 "Cascadia Mono",
    Consolas,
    "Liberation Mono",
    monospace;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  color: inherit;
  background: transparent;
  border: 0;
  resize: vertical;
}
.tools {
  border-top: 1px solid var(--line);
  padding: 3px 6px;
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--accent);
}
.tools button {
  height: 26px;
  gap: 6px;
  padding: 0 5px;
}
.tools button:first-child {
  color: var(--muted);
}
.tools :deep(:is(i, svg)) {
  width: 15px;
  height: 15px;
}
</style>
