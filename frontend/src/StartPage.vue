<script setup lang="ts">
import Icon from "./Icon.vue";
import { cycle } from "./cardKeys";
import { protocols, type Kind } from "./connections";

defineProps<{ hasSaved: boolean }>();
const emit = defineEmits<{ action: [name: Kind | "find"] }>();
const labels: Record<Kind, string> = {
  Terminal: "本地终端",
  SSH: "SSH 连接",
  Telnet: "Telnet 连接",
  RDP: "RDP 远程桌面",
  Serial: "串口连接",
};

function navigate(event: KeyboardEvent) {
  if (event.key === "ArrowUp" || event.key === "ArrowDown")
    cycle(event, event.currentTarget as HTMLElement);
}
</script>

<template>
  <div
    class="welcome"
    role="group"
    aria-labelledby="start-heading"
    @keydown="navigate"
  >
    <h1 id="start-heading">新建会话</h1>
    <button
      v-for="[icon, kind] in protocols"
      :key="kind"
      @click="emit('action', kind)"
    >
      <Icon :name="icon" />{{ labels[kind] }}
    </button>
    <button v-if="hasSaved" class="open-saved" @click="emit('action', 'find')">
      <Icon name="FolderOpen" />已保存的会话
    </button>
  </div>
</template>

<style scoped>
.welcome {
  flex: 1;
  display: flex;
  flex-direction: column;
  justify-content: center;
  width: 196px;
  margin: 0 auto;
}
h1 {
  margin: 0 0 18px;
  font-size: 21px;
  font-weight: 600;
  line-height: 30px;
  text-align: center;
}
button {
  justify-content: flex-start;
  padding: 0 34px;
  height: 40px;
  gap: 12px;
  border-radius: 6px;
  font-size: 15px;
  cursor: pointer;
}
button :deep(i) {
  color: var(--muted);
}
button:is(:hover, :focus-visible):enabled {
  color: var(--accent);
  background: var(--hover);
}
button:is(:hover, :focus-visible) :deep(i) {
  color: inherit;
}
button:active:enabled {
  background: var(--session-tint);
}
.open-saved {
  position: relative;
  margin-top: 17px;
}
.open-saved::before {
  position: absolute;
  content: "";
  inset: -9px 22px auto;
  height: 1px;
  background: var(--line);
}
</style>
