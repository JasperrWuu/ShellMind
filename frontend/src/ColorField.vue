<script setup lang="ts">
import { colorNames, scheme, updateColor, type Color } from "./appearance";
const props = defineProps<{ field: Color }>();
function accept(event: Event) {
  const input = event.target as HTMLInputElement;
  updateColor(props.field, "#" + input.value.trim().replace(/^#/, ""));
  input.value = scheme.value[props.field];
}
</script>
<template>
  <div class="swatch">
    <input
      type="color"
      :aria-label="colorNames[field]"
      :title="colorNames[field]"
      :value="scheme[field]"
      @input="updateColor(field, ($event.target as HTMLInputElement).value)"
    />
    <div>
      <div v-if="field !== 'cursor'">{{ colorNames[field] }}</div>
      <input
        class="hex"
        :aria-label="colorNames[field] + '色值'"
        :value="scheme[field]"
        maxlength="7"
        @change="accept"
        @keydown.enter.prevent="($event.target as HTMLInputElement).blur()"
        spellcheck="false"
      />
    </div>
  </div>
</template>
<style scoped>
.swatch {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 13px;
  line-height: 19px;
}
input[type="color"] {
  appearance: none;
  padding: 0;
  width: 32px;
  height: 32px;
  flex: none;
  border-radius: 6px;
  overflow: hidden;
  cursor: pointer;
}
input::-webkit-color-swatch-wrapper {
  padding: 0;
}
input::-webkit-color-swatch {
  border: 1px solid #8885;
  border-radius: 6px;
}
.hex {
  font:
    12px/18px Consolas,
    monospace;
  color: var(--muted);
  width: 70px;
  border-radius: 3px;
  padding: 0 2px;
  margin-left: -2px;
}
.hex:focus {
  color: var(--ink);
}
</style>
