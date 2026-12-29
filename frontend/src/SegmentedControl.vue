<script setup lang="ts" generic="T extends string">
import { computed } from "vue";
const props = defineProps<{ label: string; options: Record<T, string> }>();
const selected = defineModel<T>({ required: true });
const keys = computed(() => Object.keys(props.options) as T[]);
function move(e: KeyboardEvent) {
  const index = keys.value.indexOf(selected.value);
  const n = keys.value.length;
  const next = {
    ArrowLeft: (index + n - 1) % n,
    ArrowRight: (index + 1) % n,
    Home: 0,
    End: n - 1,
  };
  if (!Object.hasOwn(next, e.key)) return;
  e.preventDefault();
  const i = next[e.key as keyof typeof next];
  selected.value = keys.value[i];
  (e.currentTarget as HTMLElement).querySelectorAll("button")[i]?.focus();
}
</script>
<template>
  <div
    class="segments"
    role="group"
    :aria-label="label"
    :style="{ '--count': keys.length, '--index': keys.indexOf(selected) }"
    @keydown="move"
  >
    <button
      v-for="key in keys"
      :key="key"
      type="button"
      :aria-pressed="selected === key"
      :tabindex="selected === key ? 0 : -1"
      @click="selected = key"
    >
      <slot name="icon" :value="key" />{{ options[key] }}
    </button>
  </div>
</template>
<style scoped>
.segments {
  position: relative;
  display: grid;
  grid-template-columns: repeat(var(--count), minmax(0, 1fr));
  background: var(--side);
  border-radius: 7px;
  padding: 3px;
}
.segments::before {
  content: "";
  position: absolute;
  inset: 3px auto 3px 3px;
  width: calc((100% - 6px) / var(--count));
  transform: translateX(calc(100% * var(--index)));
  transition: transform var(--selection-motion);
  border-radius: 5px;
  background: var(--white);
  box-shadow: 0 1px 3px #231e1630;
}
button {
  position: relative;
  font-size: 13px;
  gap: 6px;
  white-space: nowrap;
  color: var(--muted);
  transition: color var(--selection-motion);
}
button:hover:enabled {
  background: transparent;
  color: var(--ink);
}
button[aria-pressed="true"]:enabled {
  color: var(--accent);
}
</style>
