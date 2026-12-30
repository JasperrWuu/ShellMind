<script setup lang="ts">
import { computed } from "vue";
import Icon from "./Icon.vue";
import { prefs } from "./appearance";
import { cycle } from "./cardKeys";
import { protocols, type Kind } from "./connections";
import { display } from "./keys";

type Entry = Kind | "find";
const props = defineProps<{ hasSaved: boolean }>();
const emit = defineEmits<{ action: [name: Entry] }>();
const entries: Record<Entry, { icon: string; label: string }> = {
  Terminal: { icon: "TerminalWindow", label: "本地终端" },
  SSH: { icon: "ShieldKeyhole", label: "SSH 连接" },
  Telnet: { icon: "NetworkPrompt", label: "Telnet 连接" },
  RDP: { icon: "RemoteDesktop", label: "RDP 远程桌面" },
  Serial: { icon: "SerialPort", label: "串口连接" },
  find: { icon: "FolderBookmark", label: "打开已保存的会话" },
};
const actions = computed(() => {
  const names: Entry[] = protocols.map(([, kind]) => kind);
  if (props.hasSaved) names.push("find");
  return names.map((name) => ({
    name,
    ...entries[name],
    key: prefs.bindings[name],
  }));
});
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
      v-for="{ name, icon, label, key } in actions"
      :key="name"
      :data-entry="name"
      :class="{ 'open-saved': name === 'find' }"
      :aria-keyshortcuts="key?.replace('Ctrl+', 'Control+') || undefined"
      @click="emit('action', name)"
    >
      <Icon class="entry-icon" :name="icon" />
      <span>{{ label }}</span>
      <kbd v-if="key">{{ display(key).replaceAll("+", " + ") }}</kbd>
      <Icon v-else name="ChevronRight" class="arrow" />
    </button>
  </div>
</template>

<style scoped>
.welcome {
  width: min(330px, calc(100% - 32px));
  flex: 1;
  display: flex;
  flex-direction: column;
  justify-content: center;
  margin: 0 auto;
}
h1 {
  margin: 0 14px 16px;
  font-size: 22px;
  line-height: 30px;
  font-weight: 600;
}
button {
  width: 100%;
  height: 46px;
  justify-content: flex-start;
  gap: 14px;
  padding: 0 14px;
  border-radius: 8px;
  font-size: 15px;
  cursor: pointer;
}
button:is(:hover, :focus-visible):enabled {
  background: var(--hover);
}
button:active:enabled {
  background: var(--session-tint);
}
.entry-icon,
.entry-icon :deep(svg) {
  width: 24px;
  height: 24px;
}
.entry-icon {
  color: var(--day);
}
:global(.dark .welcome .entry-icon) {
  color: var(--night);
}
[data-entry="Terminal"] {
  --day: #b04f2d;
  --night: #f3a182;
}
[data-entry="SSH"] {
  --day: #247763;
  --night: #7acbb1;
}
[data-entry="Telnet"] {
  --day: #386ca3;
  --night: #88b8ec;
}
[data-entry="RDP"] {
  --day: #735b9b;
  --night: #bba6e4;
}
[data-entry="Serial"] {
  --day: #906323;
  --night: #dfb974;
}
[data-entry="find"] {
  --day: var(--muted);
  --night: var(--muted);
}
span {
  white-space: nowrap;
}
kbd,
.arrow {
  margin-left: auto;
  color: var(--muted);
}
kbd {
  font:
    13px "Segoe UI",
    sans-serif;
  text-align: right;
}
.arrow,
.arrow :deep(svg) {
  width: 16px;
  height: 16px;
}
.arrow {
  opacity: 0.6;
}
button:is(:hover, :focus-visible) .arrow {
  opacity: 1;
}
.open-saved {
  position: relative;
  margin-top: 21px;
}
.open-saved::before {
  position: absolute;
  content: "";
  inset: -11px 14px auto;
  height: 1px;
  background: var(--line);
}
</style>
