<script setup lang="ts" generic="T">
// Both the library and search use 32px rows. Keep the native scrollbar and
// enough extra rows for keyboard focus to advance before a scroll event.
import { computed, ref, onMounted, onUnmounted, nextTick } from "vue";
const props = defineProps<{
  items: T[];
  rowKey: (row: T) => string | number;
}>();
const box = ref<HTMLElement>();
const height = 32,
  overscan = 8;
const first = ref(0),
  count = ref(32);
const start = computed(() =>
  Math.max(
    0,
    Math.min(first.value - overscan, props.items.length - count.value),
  ),
);
const visible = computed(() =>
  props.items.slice(start.value, start.value + count.value),
);
function scroll() {
  first.value = Math.floor(box.value!.scrollTop / height);
}
let observer: ResizeObserver | undefined;
onMounted(() => {
  if (typeof ResizeObserver === "undefined") return;
  observer = new ResizeObserver(([entry]) => {
    count.value = Math.ceil(entry.contentRect.height / height) + 2 * overscan;
  });
  observer.observe(box.value!);
});
onUnmounted(() => observer?.disconnect());
function reset() {
  first.value = 0;
  if (box.value) box.value.scrollTop = 0;
}
async function focus(index: number) {
  const el = box.value;
  if (!el || !props.items.length) return;
  if (index < 0) index = props.items.length - 1;
  if (index >= props.items.length) index = 0;
  if (index < start.value || index >= start.value + count.value) {
    el.focus({ preventScroll: true });
    el.scrollTop = index * height;
    scroll();
    await nextTick();
  }
  el.querySelectorAll("button")[index - start.value]?.focus();
}
function navigate(e: KeyboardEvent) {
  if (!(e.target instanceof HTMLButtonElement)) return;
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) return;
  e.preventDefault();
  e.stopPropagation();
  const index =
    Array.from(box.value!.querySelectorAll("button")).indexOf(e.target) +
    start.value;
  focus(
    e.key === "Home"
      ? 0
      : e.key === "End"
        ? -1
        : index + (e.key === "ArrowDown" ? 1 : -1),
  );
}
defineExpose({ reset, focus });
</script>
<template>
  <div ref="box" tabindex="-1" @scroll="scroll" @keydown="navigate">
    <slot name="header" />
    <div
      v-if="start"
      :style="{ height: start * height + 'px' }"
      aria-hidden="true"
    />
    <template v-for="item in visible" :key="rowKey(item)"
      ><slot :item="item"
    /></template>
    <div
      v-if="start + visible.length < items.length"
      :style="{
        height: (items.length - start - visible.length) * height + 'px',
      }"
      aria-hidden="true"
    />
  </div>
</template>
