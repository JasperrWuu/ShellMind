<script setup lang="ts">
defineProps<{ name: string }>();
const icons = import.meta.glob("../../ShellMind-MVP/03-Assets/Icons/*.svg", {
  query: "?raw",
  import: "default",
  eager: true,
});
</script>
<template>
  <i
    aria-hidden="true"
    v-html="icons['../../ShellMind-MVP/03-Assets/Icons/' + name + '.svg']"
  ></i>
</template>
<style>
i,
i svg {
  width: 18px;
  height: 18px;
  display: block;
  flex-shrink: 0;
}
</style>
