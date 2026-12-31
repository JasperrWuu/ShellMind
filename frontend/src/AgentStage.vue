<script setup lang="ts">
import { computed, ref, watch, nextTick } from "vue";
import { devices, labels, type Job } from "./agentPreview";
import Icon from "./Icon.vue";
const props = defineProps<{ job: Job }>();
defineEmits<{ close: []; take: []; resume: [] }>();
const screen = ref<HTMLElement>();
const device = computed(() => devices[props.job.selected]);
const lines = computed(() =>
  props.job.steps
    .slice(0, props.job.cursor)
    .filter((s) => s.device === props.job.selected),
);
const latest = computed(() => props.job.steps[props.job.cursor]);
watch(
  () => [props.job.selected, props.job.cursor],
  () =>
    nextTick(() => {
      if (screen.value) screen.value.scrollTop = screen.value.scrollHeight;
    }),
);
</script>
<template>
  <div class="demo-stage" @keydown.esc.stop="$emit('close')">
    <div class="demo-tabs">
      <button
        v-for="d in job.targets"
        :key="d"
        :class="{ active: d === job.selected }"
        @click="
          job.selected = d;
          job.follow = false;
        "
        :aria-pressed="d === job.selected"
      >
        <b :class="{ online: job.status !== 'offline' }" />{{ devices[d].name
        }}<Icon v-if="job.status === 'running'" name="LockKeyhole" />
      </button>
      <span>模拟终端</span>
      <button
        aria-label="关闭模拟终端"
        title="返回连接首页"
        @click="$emit('close')"
      >
        <Icon name="X" />
      </button>
    </div>
    <div class="demo-output" ref="screen">
      <div
        v-for="(line, i) of lines"
        :key="job.id + '-' + line.device + '-' + i"
        class="block"
      >
        <div v-for="(cmd, n) of line.command.split('\n')" :key="n">
          <span class="prompt">{{
            n === 0 ? "&lt;" + device.name + "&gt;" : "[" + device.name + "]"
          }}</span>{{ cmd }}
        </div>
        <div
          v-if="!line.change"
          v-for="(row, k) in line.output.split('\n')"
          :key="'row' + k"
          :class="{
            marked: row.includes('allow-pass') && i === lines.length - 1,
          }"
        >
          <template v-for="(part, h) in row.split(/(\bdown\b|\bup\b)/)" :key="h"
            ><span :class="{ down: part === 'down', up: part === 'up' }">{{
              part
            }}</span></template
          >
        </div>
      </div>
      <div v-if="job.status === 'offline'" class="down">Connection closed.</div>
      <div v-else>
        <span class="prompt">&lt;{{ device.name }}&gt;</span
        ><template
          v-if="job.status === 'running' && latest?.device === job.selected"
          >{{ latest.command.split("\n")[0] }}</template
        ><span class="caret" />
      </div>
    </div>
    <footer>
      <b :class="{ online: job.status !== 'offline' }" />{{ labels[job.status]
      }}<span>SSH</span><span>{{ device.addr }}</span>
      <button v-if="job.status === 'running'" @click="$emit('take')">
        <Icon name="MousePointer2" />接管
      </button>
      <button v-if="job.status === 'taken'" @click="$emit('resume')">
        交还 Agent
      </button>
    </footer>
  </div>
</template>
<style scoped>
.demo-stage {
  display: flex;
  flex-direction: column;
  height: 100%;
  background: var(--paper);
}
.demo-tabs {
  display: flex;
  align-items: center;
  height: 32px;
  flex: none;
  border-bottom: 1px solid var(--line);
  background: var(--side);
}
.demo-tabs button:not(:last-child) {
  flex: 0 1 136px;
  min-width: 72px;
  justify-content: start;
  padding: 0 12px;
  border-radius: 0;
  border-right: 1px solid var(--line);
}
.demo-tabs .active {
  box-shadow: inset 0 2px var(--brand);
  background: var(--paper);
}
.demo-tabs span {
  margin: 0 6px 0 auto;
  color: var(--muted);
  font-size: 12px;
  white-space: nowrap;
}
.demo-tabs i,
.demo-tabs :deep(svg),
footer :deep(:is(svg, i)) {
  width: 14px;
  height: 14px;
  color: var(--muted);
}
.demo-tabs i {
  margin-left: auto;
}
.demo-output {
  padding: 18px 20px;
  white-space: pre-wrap;
  overflow: auto;
  overflow-wrap: anywhere;
  user-select: text;
  flex: 1;
  line-height: 1.5;
  font:
    14px/21px "Cascadia Mono",
    Consolas,
    monospace;
}
.block {
  margin-bottom: 20px;
}
.prompt {
  color: var(--accent);
}
.up {
  color: var(--green);
}
.down {
  color: var(--red);
}
.marked {
  background: var(--selected);
  border-radius: 4px;
}
.caret {
  display: inline-block;
  vertical-align: text-bottom;
  background: var(--ink);
  height: 16px;
  width: 8px;
}
footer {
  padding: 0 12px;
  gap: 7px;
}
footer span {
  padding-left: 8px;
}
footer button {
  margin-left: auto;
  height: 26px;
  padding: 0 5px;
  gap: 5px;
  color: var(--accent);
}
@media (max-width: 900px) {
  footer span:first-of-type {
    display: none;
  }
  .demo-output {
    padding: 12px;
  }
}
</style>
