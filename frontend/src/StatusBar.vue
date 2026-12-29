<script setup lang="ts">
import { computed, onUnmounted, watch } from "vue";
import { doubleClickTime } from "./keys";
import { prefs } from "./appearance";
import { address } from "./connections";
import Icon from "./Icon.vue";
import type { Session } from "./terminal";
const props = defineProps<{
  tab: Session;
  toast: string;
  sync: boolean;
  active: boolean;
}>();
const emit = defineEmits<{ edit: [slot: number]; run: [slot: number] }>();
const slots = computed(() =>
  prefs.commands.flatMap((c, i) => (c ? [{ ...c, i }] : [])),
);
const endpoint = computed(() => address(props.tab.profile.config));
const state = props.tab.state;
const desktop = computed(() => props.tab.profile.config.kind === "RDP");
const status = computed(() => (state.challenge ? "待验证" : state.status));
let timer = 0;
function cancel() {
  clearTimeout(timer);
  window.removeEventListener("keydown", cancel, true);
  window.removeEventListener("pointerdown", cancel, true);
  window.removeEventListener("blur", cancel);
}
onUnmounted(cancel);
watch(
  [() => props.active, () => props.sync, () => props.tab.state.status],
  cancel,
);
function click(e: MouseEvent, i: number) {
  cancel();
  if (e.detail === 0) return emit("run", i);
  if (e.detail > 1) return;
  const attempt = props.tab.attempt(),
    wasSync = props.sync,
    c = prefs.commands[i];
  // Do not send a delayed click after the user starts another interaction.
  window.addEventListener("keydown", cancel, true);
  window.addEventListener("pointerdown", cancel, true);
  window.addEventListener("blur", cancel);
  timer = window.setTimeout(() => {
    cancel();
    if (
      props.active &&
      wasSync === props.sync &&
      attempt === props.tab.attempt() &&
      prefs.commands[i] === c &&
      !document.querySelector("dialog[open]")
    )
      emit("run", i);
  }, doubleClickTime);
}
function edit(i: number) {
  cancel();
  if (!desktop.value) emit("edit", i);
}
</script>
<template>
  <footer
    class="statusbar"
    @dblclick="edit(prefs.commands.indexOf(null))"
    :title="
      tab.label +
      ' · ' +
      endpoint +
      ' · ' +
      status +
      (state.cols ? ' · UTF-8 · ' + state.cols + ' × ' + state.rows : '')
    "
  >
    <b :class="{ online: state.status === '已连接' }" />
    <div class="status">{{ status }}</div>
    <span class="kind">{{ tab.profile.config.kind }}</span>
    <span class="endpoint">{{ endpoint }}</span>
    <em v-if="desktop" role="status">{{ toast || "远程桌面" }}</em>
    <template v-else>
      <div
        class="commands"
        v-if="slots.length && !prefs.hideCommands"
        @wheel.prevent="
          ($event.currentTarget as HTMLElement).scrollLeft += $event.deltaY
        "
      >
        <button
          v-for="c in slots"
          :key="c.i"
          :title="
            'Alt+' +
            ((c.i + 1) % 10) +
            ' · ' +
            c.name +
            '\n' +
            c.text +
            '\n双击编辑'
          "
          @click="click($event, c.i)"
          @dblclick.stop="edit(c.i)"
          @contextmenu.stop.prevent="edit(c.i)"
        >
          <kbd>{{ (c.i + 1) % 10 }}</kbd>
          <div>{{ c.name }}</div>
        </button>
      </div>
      <div class="metrics" v-if="state.cols && state.rows">
        UTF-8 <span>{{ state.cols }} × {{ state.rows }}</span>
      </div>
      <Icon v-if="sync" name="Broadcast" class="sync-icon" />
      <button
        class="manage"
        aria-label="管理快捷命令"
        title="管理快捷命令 · 双击状态栏新建"
        @click="edit(-1)"
        @dblclick.stop
      >
        <Icon name="Keyboard" />
      </button>
    </template>
  </footer>
</template>
<style scoped>
footer.statusbar {
  padding: 0 8px 0 14px;
  gap: 9px;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
footer.statusbar .endpoint {
  min-width: 40px;
  flex: 0 1 auto;
}
footer.statusbar .commands {
  display: flex;
  overflow: auto;
  scrollbar-width: none;
  min-width: 0;
  flex: 0 2 auto;
  gap: 2px;
  padding-inline: 6px;
  border-left: 1px solid var(--border);
}
button {
  height: 24px;
  gap: 5px;
  padding: 0 6px;
  flex: none;
}
button:hover:enabled {
  color: var(--accent);
  background: var(--selected);
}
button div {
  text-overflow: ellipsis;
  overflow: hidden;
  max-width: 95px;
}
kbd {
  font: 12px "Segoe UI";
  background: var(--white);
  border: 1px solid var(--line);
  border-radius: 4px;
  line-height: 15px;
  min-width: 16px;
}
.metrics,
.manage {
  margin-left: auto;
}
.metrics span {
  margin-left: 7px;
}
.metrics ~ .manage,
.sync-icon ~ .manage {
  margin-left: 0;
}
.sync-icon {
  color: var(--warn);
}
@container (max-width:740px) {
  .metrics {
    display: none;
  }
  .metrics ~ .manage {
    margin-left: auto;
  }
}
@container (max-width:570px) {
  .status,
  .commands button div {
    display: none;
  }
  .commands button {
    min-width: 21px;
    padding: 0 2px;
  }
  footer.statusbar {
    gap: 6px;
    padding-inline: 9px 4px;
  }
  .kind {
    border: 0;
    padding: 0;
  }
}
@container (max-width:270px) {
  .commands,
  .kind {
    display: none !important;
  }
  footer.statusbar .endpoint {
    padding: 0;
    border: 0;
  }
}
</style>
