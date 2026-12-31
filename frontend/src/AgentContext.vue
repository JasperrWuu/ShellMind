<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import { available, capture, describe, matchSource, type Quote } from "./agent";
import type { Session } from "./terminal";
import { address } from "./connections";
import { openCard } from "./cardKeys";
import Icon from "./Icon.vue";
import { MAX_DEPLOY_TARGETS } from "./agentDeploy";

const props = defineProps<{
  tabs: Session[];
  initial: Quote[];
  preferred?: number;
  refresh?: boolean;
  endpoint: string;
  localOnly?: boolean;
  model: string;
}>();
const emit = defineEmits<{ close: []; add: [quotes: Quote[]] }>();
const dialog = ref<HTMLDialogElement>();
const candidates = computed(() => props.tabs.filter(available));
const quotes = ref<Quote[]>([]);
const missed = ref<string[]>([]);
const error = ref("");
const numberFor = (id: number) =>
  quotes.value.findIndex((q) => q.session === id) + 1;
const allSelected = computed(() =>
  candidates.value.every((t) => numberFor(t.id)),
);
async function showLatest(el: Element) {
  // v-model initializes the textarea after its VNode mount hook.
  await nextTick();
  if (el instanceof HTMLTextAreaElement) el.scrollTop = el.scrollHeight;
}
const problem = computed(() =>
  quotes.value.find((q) => !matchSource(props.tabs, q) || !q.text.trim()),
);
function read(tab: Session) {
  error.value = "";
  if (!available(tab)) return;
  const index = quotes.value.findIndex((q) => q.session === tab.id);
  if (index < 0 && quotes.value.length >= MAX_DEPLOY_TARGETS) return;
  try {
    const q = capture(tab);
    if (index < 0) quotes.value.push(q);
    else quotes.value[index] = q;
  } catch {
    error.value = "无法读取 " + tab.label + "，请检查会话后重试。";
  }
}
function remove(id: number) {
  quotes.value = quotes.value.filter((q) => q.session !== id);
}
function toggle(tab: Session) {
  if (quotes.value.some((q) => q.session === tab.id)) remove(tab.id);
  else read(tab);
}
function all() {
  if (allSelected.value) quotes.value = [];
  else
    for (const tab of candidates.value)
      if (!quotes.value.some((q) => q.session === tab.id)) read(tab);
}
function add() {
  if (quotes.value.length && !problem.value) emit("add", quotes.value);
}
onMounted(() => {
  openCard(dialog.value);
  if (props.refresh) {
    for (const q of props.initial) {
      const tab = matchSource(props.tabs, q);
      if (tab) read(tab);
      else missed.value.push(q.label);
    }
  } else if (props.initial.length) {
    quotes.value = props.initial.map((q) => ({ ...q }));
  } else {
    const tab = candidates.value.find((t) => t.id === props.preferred);
    if (tab) read(tab);
  }
});
</script>
<template>
  <dialog
    ref="dialog"
    tabindex="-1"
    class="agent-dialog context-dialog"
    aria-labelledby="read-heading"
    @cancel.prevent="emit('close')"
  >
    <h2 id="read-heading">
      <Icon name="Panes" />读取会话<button
        aria-label="关闭读取会话"
        @click="emit('close')"
      >
        <Icon name="X" />
      </button>
    </h2>
    <div class="receiver" :title="endpoint">
      <Icon name="Sparkles" /><span>{{ model }} · {{ endpoint }}</span>
    </div>
    <div class="workspace">
      <div class="choices">
        <div class="group-heading">
          文本会话 · {{ candidates.length }}
          <button
            v-if="candidates.length && candidates.length <= MAX_DEPLOY_TARGETS"
            @click="all"
          >
            {{ allSelected ? "清空" : "全选" }}
          </button>
        </div>
        <div class="source-list">
          <label
            v-for="t in candidates"
            :key="t.id"
            :title="describe(t)"
            class="agent-check"
            :class="{ chosen: numberFor(t.id) }"
          >
            <input
              type="checkbox"
              :aria-label="describe(t)"
              :checked="!!numberFor(t.id)"
              :disabled="
                quotes.length >= MAX_DEPLOY_TARGETS && !numberFor(t.id)
              "
              @change="toggle(t)"
            />
            <span
              >{{ t.label
              }}<small
                >{{ t.profile.config.kind }} ·
                {{ address(t.profile.config) }}</small
              ></span
            >
            <span class="alias" v-if="numberFor(t.id)"
              >S{{ numberFor(t.id) }}</span
            >
          </label>
          <p v-if="!candidates.length">暂无已连接的文本会话。</p>
        </div>
      </div>
      <div class="previews">
        <div class="group-heading">
          内容预览 · 已选 {{ quotes.length }} / {{ MAX_DEPLOY_TARGETS }}
        </div>
        <div class="source-list">
          <p v-if="missed.length" role="alert">
            以下会话已断开或重连，未读取原目标。{{ missed.join("、") }}
          </p>
          <p v-if="!quotes.length">勾选左侧会话，读取各自最近的终端输出。</p>
          <div v-for="(q, i) in quotes" :key="q.session" class="source">
            <div class="source-name">
              <strong>S{{ i + 1 }}</strong
              ><span :title="q.label">{{ q.label }}</span>
              <button
                v-if="matchSource(tabs, q)"
                :aria-label="'刷新 ' + q.label"
                title="重新读取最近输出，将覆盖本次编辑"
                @click="read(matchSource(tabs, q)!)"
              >
                <Icon name="RefreshCw" />
              </button>
              <button
                :aria-label="'移除 ' + q.label"
                title="移除引用"
                @click="remove(q.session)"
              >
                <Icon name="X" />
              </button>
            </div>
            <small
              >{{ q.selection ? "选区" : "最近输出" }} ·
              {{ new Date(q.captured).toLocaleTimeString()
              }}<span v-if="q.truncated"> · 已截断</span></small
            >
            <textarea
              :key="q.captured"
              @vue:mounted="showLatest($event.el as Element)"
              :aria-label="'S' + (i + 1) + ' 内容预览'"
              v-model="q.text"
              maxlength="12000"
              spellcheck="false"
              rows="4"
              placeholder="暂无输出，请刷新或移除此会话。"
            />
            <small role="alert" v-if="!matchSource(tabs, q)"
              >连接已变化，请移除后重新选择。</small
            >
            <small role="alert" v-else-if="!q.text.trim()"
              >内容为空，请刷新或移除。</small
            >
          </div>
        </div>
      </div>
    </div>
    <p v-if="error" role="alert">{{ error }}</p>
    <div class="actions">
      <small v-if="localOnly">预览仅保留在本窗口，请先删去敏感信息。</small>
      <small v-else>请删去敏感信息。发送问题时才会将内容提交给模型。</small>
      <button @click="emit('close')">取消</button>
      <button
        class="primary"
        :disabled="!quotes.length || !!problem"
        @click="add"
      >
        {{ localOnly ? "添加到任务" : "添加到问题" }}
      </button>
    </div>
  </dialog>
</template>
<style scoped>
.context-dialog {
  width: min(732px, 96vw);
}
.receiver {
  margin: -4px 0 16px;
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--muted);
  font-size: 13px;
}
.receiver span,
.choices span,
.choices small {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.workspace {
  display: grid;
  grid-template-columns: minmax(196px, 32%) 1fr;
  border-block: 1px solid var(--line);
  min-height: 0;
  height: min(50vh, 400px);
}
.choices,
.previews {
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.choices {
  border-right: 1px solid var(--line);
  padding-right: 12px;
}
.previews {
  padding-left: 16px;
}
.group-heading {
  display: flex;
  align-items: center;
  font-weight: 500;
  font-size: 13px;
  min-height: 40px;
}
.group-heading button {
  margin-left: auto;
  font-weight: 400;
  color: var(--accent);
  font-size: 13px;
  padding: 0 6px;
  height: 26px;
}
.source-list {
  overflow: auto;
  min-height: 0;
  padding: 0 4px 8px;
  overscroll-behavior: contain;
}
.choices .source-list {
  padding-inline: 0;
}
.source-list > p {
  font-size: 13px;
  line-height: 1.6;
}
.source-list > p:not([role="alert"]) {
  color: var(--muted);
}
.choices label {
  padding: 8px;
  margin-bottom: 3px;
  border-radius: 5px;
}
.choices .alias {
  margin-left: auto;
  flex: none;
  font-size: 12px;
}
.choices label:hover {
  background: var(--hover);
}
.choices label.chosen {
  background: var(--selected);
  color: var(--accent);
}
.choices small,
.source small {
  display: block;
  margin-top: 3px;
}
.source small span {
  color: var(--warn);
}
.source + .source {
  margin-top: 14px;
  padding-top: 10px;
  border-top: 1px solid var(--line);
}
.source-name button {
  height: 26px;
  min-width: 26px;
}
.context-dialog .actions {
  border: 0;
  padding-top: 0;
  margin-top: 18px;
}
</style>
