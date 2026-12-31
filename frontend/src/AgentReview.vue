<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted, watch } from "vue";
import { openCard } from "./cardKeys";
import Icon from "./Icon.vue";
import { proposals, matchSource, resultLabel, type Turn } from "./agent";
import {
  createAgentDeployment,
  deploymentError,
  type DeploymentItem,
  type DeploymentResult,
} from "./agentDeploy";
import type { Session } from "./terminal";

const props = defineProps<{ turn: Turn; tabs: Session[]; blocked?: boolean }>();
const emit = defineEmits<{
  close: [];
  done: [result: DeploymentResult[], edits: Record<number, string>];
  recheck: [];
}>();
const dialog = ref<HTMLDialogElement>();
const drafts = ref(
  proposals(props.turn).map((item) => ({
    ...item,
    checked: false,
  })),
);
type Draft = (typeof drafts.value)[number];
const { run, cancel, results, running } = createAgentDeployment();
const started = ref(false);
const clock = ref(Date.now());
const chosen = computed(() => drafts.value.filter((d) => d.checked));
const message = ref("");
function check(d: Draft) {
  const tab = matchSource(props.tabs, d.source);
  if (!tab) return "连接已断开或重连，请重新读取。";
  if (tab.outputVersion() !== d.source.output)
    return "终端输出已变化，请重新读取后生成配置。";
  if (clock.value - d.source.captured > 600_000)
    return "快照已超过 10 分钟，请重新读取。";
  return deploymentError({ tab, attempt: d.source.attempt, text: d.text });
}
function review(d: Draft, checked: boolean) {
  if (started.value) return;
  d.checked = checked && !check(d);
  message.value = "";
}
function inspect() {
  clock.value = Date.now();
  for (const d of chosen.value) {
    if (check(d)) {
      d.checked = false;
      message.value = "终端状态已变化，请重新核对并勾选目标。";
    }
  }
}
let timer = 0;
onMounted(() => {
  openCard(dialog.value);
  // The xterm cursor is not a Vue signal. Refresh prompt guards during review.
  timer = window.setInterval(inspect, 400);
});
onUnmounted(() => {
  clearInterval(timer);
  cancel();
});
watch(
  () => props.blocked,
  (v) => {
    if (v) cancel("工作区状态已变化，下发已停止");
  },
  { flush: "sync" },
);
function close() {
  if (running.value) cancel();
  else emit("close");
}
async function confirm() {
  if (
    started.value ||
    props.turn.results ||
    !chosen.value.length ||
    props.blocked
  )
    return;
  const count = chosen.value.length;
  inspect();
  if (chosen.value.length !== count) return;
  const items: DeploymentItem[] = [];
  const edits: Record<number, string> = {};
  for (const d of chosen.value) {
    const tab = matchSource(props.tabs, d.source);
    if (!tab || check(d)) return;
    items.push({ tab, attempt: d.source.attempt, text: d.text });
    edits[d.index] = d.text;
  }
  started.value = true;
  clearInterval(timer);
  await run(items, () => !!dialog.value?.open && !props.blocked);
  emit(
    "done",
    results.value.map((item) => ({ ...item })),
    edits,
  );
}
</script>
<template>
  <dialog
    ref="dialog"
    tabindex="-1"
    class="agent-dialog review-dialog"
    aria-labelledby="review-heading"
    @cancel.prevent="close"
  >
    <h2 id="review-heading">
      <Icon name="ListChecks" />{{
        !started ? "审核配置" : running ? "正在下发" : "下发结果"
      }}
      <button v-if="!running" aria-label="关闭配置审核" @click="close">
        <Icon name="X" />
      </button>
    </h2>
    <template v-if="!started">
      <div class="explain">
        <Icon
          name="TriangleAlert"
        />核对每台设备和命令后勾选。各会话将同时开始，逐行发送并回车，已发送的命令无法撤回。
      </div>
      <div class="targets">
        <div v-for="d in drafts" :key="d.target" class="target">
          <div class="source-name">
            <strong>S{{ d.target + 1 }}</strong
            ><span :title="d.source.label">{{ d.source.label }}</span
            ><small>{{ d.source.protocol }}</small>
          </div>
          <textarea
            v-model="d.text"
            :aria-label="'S' + (d.target + 1) + ' 下发命令'"
            :rows="Math.min(10, Math.max(2, d.text.split('\n').length))"
            spellcheck="false"
            @input="d.checked = false"
          />
          <div class="checkline">
            <small v-if="check(d)" role="alert">{{ check(d) }}</small>
            <code v-else :title="matchSource(tabs, d.source)?.prompt()">{{
              matchSource(tabs, d.source)?.prompt()
            }}</code>
            <label class="agent-check"
              ><input
                type="checkbox"
                :disabled="!!check(d) || blocked"
                :checked="d.checked"
                @change="review(d, ($event.target as HTMLInputElement).checked)"
                :aria-label="'确认 S' + (d.target + 1) + ' ' + d.source.label"
              />已核对</label
            >
          </div>
        </div>
      </div>
      <small v-if="blocked" role="alert"
        >请先关闭同步输入，等待快捷命令和其他操作结束。</small
      >
      <small v-else-if="message" role="alert">{{ message }}</small>
      <div class="actions">
        <small>已核对 {{ chosen.length }} / {{ drafts.length }} 个会话</small>
        <button @click="close">取消</button>
        <button
          class="primary"
          :disabled="!chosen.length || blocked"
          @click="confirm"
        >
          确认下发{{ chosen.length ? " (" + chosen.length + ")" : "" }}
        </button>
      </div>
    </template>
    <template v-else>
      <div class="targets" role="status">
        <div v-for="r in results" :key="r.id" class="target">
          <div class="source-name">
            <Icon
              :name="
                r.status === 'sent'
                  ? 'CircleCheck'
                  : r.status === 'sending'
                    ? 'Clock3'
                    : 'CircleAlert'
              "
            /><span>{{ resultLabel(turn, r) }}</span
            >{{ r.sent }} / {{ r.total }} 行
          </div>
          <small
            :class="{
              failure: !['sending', 'sent', 'pending'].includes(r.status),
            }"
            >{{ r.message }}</small
          >
        </div>
      </div>
      <div class="actions">
        <small>计数仅表示已进入发送队列，请核对设备回显。</small>
        <button v-if="running" @click="cancel()">停止下发</button>
        <template v-else>
          <button @click="close">完成</button>
          <button class="primary" @click="emit('recheck')">读取回显</button>
        </template>
      </div>
    </template>
  </dialog>
</template>
<style scoped>
.explain {
  display: flex;
  align-items: start;
  gap: 8px;
  color: var(--warn);
  background: var(--warnBg);
  font-size: 13px;
  padding: 10px 12px;
  line-height: 20px;
  border-radius: 6px;
  margin-bottom: 12px;
}
.targets {
  overflow: auto;
  min-height: 0;
  padding: 0 4px 4px;
}
.target {
  padding: 8px 0 0;
}
.target + .target {
  border-top: 1px solid var(--line);
  margin-top: 12px;
  padding-top: 14px;
}
.target > .source-name {
  font-size: 14px;
}
.review-dialog .source-name > span {
  white-space: normal;
  overflow-wrap: anywhere;
  user-select: text;
}
.target > small {
  display: block;
  margin-top: 6px;
}
.checkline {
  display: flex;
  align-items: center;
  gap: 12px;
  justify-content: space-between;
  margin-top: 8px;
}
.checkline label {
  flex: none;
}
.checkline code {
  font:
    13px "Cascadia Mono",
    Consolas,
    monospace;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--muted);
}
.targets .failure {
  color: var(--red);
}
</style>
