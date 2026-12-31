<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { Session } from "./terminal";
import {
  available,
  capture,
  contextPayload,
  describe,
  matchSource,
  proposals,
  resultLabel,
  recentTurns,
  type AgentConfig,
  type Conversation,
  type Turn,
  type Quote,
} from "./agent";
import type { DeploymentResult } from "./agentDeploy";
import AgentSettings from "./AgentConfig.vue";
import AgentAnswer from "./AgentAnswer.vue";
import AgentContext from "./AgentContext.vue";
import AgentReview from "./AgentReview.vue";
import AgentStudio from "./AgentStudio.vue";
import { insecureReceiver } from "./agent";
import AgentSheet from "./AgentSheet.vue";
import "./agentDialogs.css";
import Icon from "./Icon.vue";
import SelectMenu from "./SelectMenu.vue";
import logo from "../../ShellMind-MVP/03-Assets/ShellMind-Cat.svg";

const props = defineProps<{
  tabs: Session[];
  current?: Session;
  blocked?: boolean;
  visible?: boolean;
  stage?: boolean;
  initialView?: "chat" | "tasks";
}>();
defineEmits<{ attention: [count: number] }>();
const tasks = ref(props.initialView !== "chat");
const studioModal = ref(false);
const httpConfirm = ref(""),
  httpAccepted = ref("");
const studio = ref<InstanceType<typeof AgentStudio>>();
const waiting = ref(0);
const modal = defineModel<boolean>("modal", { required: true });
const panel = ref<"settings" | "context" | "review">();
const config = ref<AgentConfig>();
const loading = ref(true),
  error = ref(""),
  historyOpen = ref(false);
const input = ref<HTMLTextAreaElement>(),
  chat = ref<HTMLElement>();
let nextId = 0,
  sequence = Date.now();
const pending = ref(0);
const blank = (model = ""): Conversation => ({
  id: ++nextId,
  model,
  turns: [],
  quotes: [],
  draft: "",
});
const thread = ref(blank());
const history = ref<Conversation[]>([]);
const selected = ref(0);
const sources = computed(() => props.tabs.filter(available));
const source = computed(() =>
  sources.value.find((t) => t.id === selected.value),
);
const attached = computed(() => thread.value.quotes);
const selection = computed(() =>
  attached.value.length === 1 && attached.value[0].selection
    ? attached.value[0]
    : undefined,
);
const stale = computed(() =>
  attached.value.some((q) => !matchSource(props.tabs, q)),
);
const latest = computed(() => thread.value.turns.at(-1));
const actions = computed(() =>
  latest.value && !latest.value.results ? proposals(latest.value) : [],
);
const reread = ref<Quote[]>();
const feedback = ref(false);
watch(
  [panel, studioModal],
  ([which, busy]) => (modal.value = !!which || busy),
  { flush: "sync" },
);
watch(
  panel,
  (v) => {
    if (v !== "context") {
      reread.value = undefined;
      feedback.value = false;
    }
  },
  { flush: "sync" },
);
function read(refresh?: Quote[], review = false) {
  reread.value = refresh;
  feedback.value = review;
  panel.value = "context";
}
function add(quotes: Quote[]) {
  thread.value.quotes = quotes;
  if (feedback.value && !thread.value.draft.trim())
    thread.value.draft =
      "请逐台检查最新回显，说明哪些配置已经生效、哪些还需要验证。";
  error.value = "";
  panel.value = undefined;
  nextTick(() => input.value?.focus());
}
function completed(results: DeploymentResult[], edits: Record<number, string>) {
  if (!latest.value) return;
  Object.assign(latest.value.drafts, edits);
  latest.value.results = results;
  bottom();
}
function recheck(turn: Turn) {
  const ids = turn.results?.map((r) => r.id);
  read(
    turn.quotes.filter((q) => !ids || ids.includes(q.session)),
    !!ids,
  );
}
const options = computed(() =>
  sources.value.map((t) => ({
    value: t.id,
    label: t.label,
    icon: "SquareTerminal",
    title: describe(t),
  })),
);
watch(
  () => [props.current?.id, ...sources.value.map((t) => t.id)],
  () => {
    if (
      !source.value ||
      (props.current?.id !== selected.value && !attached.value.length)
    ) {
      selected.value =
        sources.value.find((t) => t.id === props.current?.id)?.id ??
        source.value?.id ??
        sources.value[0]?.id ??
        0;
    }
  },
  { immediate: true },
);

function bottom() {
  nextTick(() => {
    if (chat.value) chat.value.scrollTop = chat.value.scrollHeight;
  });
}
function switchThread(next: Conversation) {
  if (pending.value) return;
  const old = thread.value;
  history.value = history.value.filter((t) => t.id !== next.id);
  if (
    next.id !== old.id &&
    (old.turns.length || old.draft || old.quotes.length)
  )
    history.value.unshift(old);
  history.value.length = Math.min(history.value.length, 20);
  thread.value = next;
  historyOpen.value = false;
  error.value = "";
  bottom();
  nextTick(() => input.value?.focus());
}
function changeModel(model: string) {
  if (model === thread.value.model) return;
  if (thread.value.turns.length) {
    const next = {
      ...blank(model),
      draft: thread.value.draft,
      quotes: thread.value.quotes,
    };
    thread.value.draft = "";
    thread.value.quotes = [];
    switchThread(next);
  } else thread.value.model = model;
}
function saved(value: AgentConfig) {
  httpAccepted.value = "";
  if (config.value && config.value.endpoint !== value.endpoint) {
    history.value = [];
    thread.value = blank();
  }
  config.value = value;
  if (!value.models.includes(thread.value.model)) changeModel(value.models[0]);
  history.value = history.value.filter((t) => value.models.includes(t.model));
  panel.value = undefined;
  error.value = "";
  nextTick(() => input.value?.focus());
}
onMounted(async () => {
  try {
    const stored = await invoke<AgentConfig | null>("load_agent");
    if (stored?.models?.length) {
      config.value = stored;
      thread.value.model = stored.models[0];
    }
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
});
function quote() {
  const t = source.value;
  const text = t?.selection();
  if (!t || !text?.trim()) {
    error.value = "请先在所选终端中选中要引用的文字。";
    return;
  }
  if (text.length > 12000) {
    error.value = "选区超过 12,000 个字符，请缩小范围。";
    return;
  }
  add([capture(t, text)]);
}
const asking = ref("");
async function ask() {
  const target = thread.value;
  const question = target.draft.trim();
  const provider = config.value;
  if (!provider || !question || pending.value) return;
  if (
    insecureReceiver(provider.endpoint) &&
    httpAccepted.value !== provider.endpoint
  ) {
    httpConfirm.value = provider.endpoint;
    modal.value = true;
    return;
  }
  const quotes = target.quotes.map((q) => ({ ...q }));
  if (quotes.some((q) => !q.text.trim())) {
    error.value = "请填写或移除空白引用。";
    return;
  }
  if (!selection.value && stale.value) {
    error.value = "连接已变化，请重新读取或移除失效的引用。";
    return;
  }
  const id = (pending.value = ++sequence);
  error.value = "";
  asking.value = question;
  target.draft = "";
  bottom();
  try {
    const answer = await invoke<string>("ask_agent", {
      ...(insecureReceiver(provider.endpoint)
        ? { confirmed: httpAccepted.value }
        : {}),
      id,
      address: provider.endpoint,
      model: target.model,
      history: recentTurns(target.turns, quotes),
      question,
      contexts: contextPayload(quotes),
    });
    if (pending.value !== id) return;
    target.turns.push({ question, answer, quotes, drafts: {} });
    target.quotes = [];
  } catch (e) {
    if (pending.value === id) {
      target.draft = question;
      error.value = String(e);
    }
  } finally {
    if (pending.value === id) {
      pending.value = 0;
      bottom();
    }
  }
}
function stop() {
  const id = pending.value;
  if (!id) return;
  pending.value = 0;
  thread.value.draft = asking.value;
  error.value = "已停止生成，问题已保留。";
  invoke("stop_agent", { id }).catch(() => {
    error.value = "已忽略回复，服务端可能仍在处理请求。";
  });
}
onUnmounted(stop);
function submit(e: KeyboardEvent) {
  if (e.isComposing || e.shiftKey) return;
  e.preventDefault();
  if (!e.repeat) void ask();
}
</script>
<template>
  <div
    class="agent"
    role="complementary"
    aria-label="AI Assistant"
    @keydown.esc.stop="historyOpen = false"
  >
    <div class="title">
      <div class="views">
        <button :aria-pressed="tasks" @click="tasks = true">
          AI Agent<span class="busy" v-if="waiting && !tasks" />
        </button>
        <button :aria-pressed="!tasks" @click="tasks = false">
          问答<span v-if="pending" class="busy"></span>
        </button>
      </div>
      <template v-if="tasks">
        <button title="新任务" aria-label="新任务" @click="studio?.create()">
          <Icon name="Plus" />
        </button>
        <button
          :title="waiting ? waiting + ' 个任务待处理' : '任务记录'"
          aria-label="任务记录"
          :aria-pressed="studio?.listing"
          @click="studio?.toggleList()"
        >
          <Icon :name="studio?.listing ? 'X' : 'History'" /><span
            class="busy"
            v-if="waiting"
          ></span>
        </button>
      </template>
      <template v-else>
        <button
          title="新对话"
          aria-label="新对话"
          :disabled="!!pending || !config"
          @click="switchThread(blank(thread.model))"
        >
          <Icon name="Plus" />
        </button>
        <button
          title="历史记录"
          aria-label="历史记录"
          :aria-pressed="historyOpen"
          :disabled="!!pending"
          @click="historyOpen = !historyOpen"
        >
          <Icon :name="historyOpen ? 'X' : 'History'" />
        </button>
      </template>
    </div>
    <AgentSheet
      v-if="httpConfirm"
      title="确认未加密连接"
      icon="ShieldQuestionMark"
      @close="
        httpConfirm = '';
        modal = false;
      "
    >
      <p>{{ httpConfirm }}</p>
      <p>
        连接未加密，密钥、问题和引用的终端内容可能被读取或篡改。是否向此地址发送？
      </p>
      <template #actions
        ><button
          @click="
            httpConfirm = '';
            modal = false;
          "
        >
          取消</button
        ><button
          class="primary"
          @click="
            httpAccepted = httpConfirm;
            httpConfirm = '';
            modal = false;
            ask();
          "
        >
          确认并发送
        </button></template
      >
    </AgentSheet>
    <AgentStudio
      ref="studio"
      v-show="tasks"
      :active="tasks && visible !== false"
      :stage="!!stage"
      :current="current"
      :tabs="tabs"
      :model="thread.model"
      :endpoint="config?.endpoint"
      v-model:modal="studioModal"
      @attention="
        waiting = $event;
        $emit('attention', $event);
      "
      @chat="tasks = false"
    />
    <div class="chat-view" v-show="!tasks">
      <div v-if="historyOpen" class="history">
        <small>仅保留在当前窗口中</small>
        <div v-for="item in [thread, ...history]" :key="item.id">
          <button
            :aria-current="item.id === thread.id"
            @click="switchThread(item)"
          >
            <span>{{ item.turns[0]?.question || item.draft || "新对话" }}</span>
            <small>{{ item.model }}</small>
          </button>
          <button
            title="删除对话"
            aria-label="删除对话"
            @click="
              item === thread
                ? (thread = blank(thread.model))
                : (history = history.filter((t) => t !== item))
            "
          >
            <Icon name="Trash2" />
          </button>
        </div>
      </div>
      <div
        v-show="!historyOpen"
        ref="chat"
        class="chat"
        role="log"
        :key="thread.id"
      >
        <div v-if="!thread.turns.length && !pending && !loading" class="intro">
          <img :src="logo" alt="" width="22" height="22" />
          <div v-if="config">
            点击「读取会话」对比多台设备的输出，或用加号引用选区。<small
              >配置命令需逐台核对，确认后才会下发。</small
            >
          </div>
          <div v-else>
            连接模型，分析多个会话并审核配置。
            <button class="secondary" @click="panel = 'settings'">
              <Icon name="Settings" />配置模型
            </button>
          </div>
        </div>
        <div v-for="(turn, i) in thread.turns" :key="i" class="turn">
          <div class="question">
            {{ turn.question }}
            <details v-for="(q, j) in turn.quotes" :key="q.session">
              <summary>
                S{{ j + 1 }} · {{ q.label }}{{ q.truncated ? " · 已截断" : "" }}
              </summary>
              {{ q.text }}
            </details>
          </div>
          <AgentAnswer
            :answer="turn.answer"
            :quotes="turn.quotes"
            :locked="!!turn.results"
            v-model:drafts="turn.drafts"
          />
          <small
            v-if="
              turn === latest &&
              turn.quotes.length &&
              !turn.results &&
              !actions.length &&
              turn.answer.includes('```shellmind')
            "
            role="alert"
          >
            配置块不完整或目标不明确，请重新读取并让模型按会话编号生成。
          </small>
          <div v-if="turn.results" class="report">
            <div v-for="r in turn.results" :key="r.id">
              <span
                >{{ resultLabel(turn, r) }} · 已发送 {{ r.sent }} /
                {{ r.total }} 行</span
              >
              <small :class="{ failure: r.status !== 'sent' }">{{
                r.message
              }}</small>
            </div>
          </div>
          <div
            v-if="turn === latest && turn.quotes.length && !pending"
            class="follow"
          >
            <button v-if="!attached.length" @click="recheck(turn)">
              <Icon name="RefreshCw" />{{
                turn.results ? "读取回显" : "再次读取"
              }}
            </button>
            <button
              class="secondary"
              v-if="actions.length"
              @click="panel = 'review'"
            >
              <Icon name="ListChecks" />审核下发 ({{ actions.length }})
            </button>
          </div>
        </div>
        <template v-if="pending">
          <div class="question">{{ asking }}</div>
          <div class="intro">
            <img :src="logo" alt="" width="22" height="22" />正在生成…
          </div>
        </template>
      </div>
      <div v-if="!historyOpen" class="compose">
        <div v-if="error" role="alert">
          <Icon name="CircleAlert" />{{ error }}
        </div>
        <div v-if="attached.length" class="quote">
          <div>
            <button
              class="summary"
              :disabled="!!pending"
              @click="read()"
              title="查看、编辑或添加会话"
            >
              <Icon name="SquareTerminal" /><span
                >{{ stale ? "历史片段 · " : ""
                }}{{
                  attached.length === 1
                    ? attached[0].label
                    : attached.length + " 个会话"
                }}</span
              ><Icon name="Pencil" />
            </button>
            <button
              aria-label="移除引用"
              :disabled="!!pending"
              @click="
                thread.quotes = [];
                error = '';
              "
            >
              <Icon name="X" />
            </button>
          </div>
          <textarea
            v-if="selection"
            v-model="selection.text"
            :readonly="!!pending"
            maxlength="12000"
            aria-label="引用片段"
            spellcheck="false"
            rows="3"
          />
          <ul v-if="attached.length > 1" class="aliases">
            <li v-for="(q, i) in attached" :key="q.session" :title="q.label">
              S{{ i + 1 }} · {{ q.label }}
            </li>
          </ul>
          <small :title="config?.endpoint"
            >本次发送至 {{ config?.endpoint }}</small
          >
        </div>
        <textarea
          ref="input"
          v-model="thread.draft"
          aria-label="问题"
          rows="2"
          maxlength="12000"
          :disabled="!config"
          :readonly="!!pending"
          :placeholder="
            !config
              ? '请先配置模型'
              : pending
                ? '正在等待回复…'
                : attached.length
                  ? attached.length > 1
                    ? '用 S1、S2 指定会话或一起分析…'
                    : '分析输出或描述要下发的配置…'
                  : '输入问题…'
          "
          @keydown.enter="submit"
        />
        <div class="row">
          <button
            title="引用所选终端文字"
            aria-label="引用所选终端文字"
            v-if="!attached.length"
            :disabled="!config || !!pending || !source"
            @click="quote"
          >
            <Icon name="Plus" />
          </button>
          <SelectMenu
            v-if="source && !attached.length"
            v-model="selected"
            compact
            label="选择上下文会话"
            :options="options"
            :disabled="!!pending"
          />
          <span v-else-if="!attached.length" class="standalone"
            ><Icon name="SquareTerminal" />独立对话</span
          >
          <button
            class="read"
            title="选择一个或多个文本会话，预览最近输出"
            :disabled="!config || !!pending || !sources.length"
            @click="read()"
          >
            <Icon name="Panes" />{{ attached.length ? "管理会话" : "读取会话" }}
          </button>
          <button
            v-if="pending"
            class="send"
            aria-label="停止生成"
            title="停止生成"
            @click="stop"
          >
            <Icon name="Square" />
          </button>
          <button
            v-else
            class="send"
            aria-label="发送"
            :title="
              config
                ? '发送至 ' +
                  config.endpoint +
                  ' · Enter 发送，Shift + Enter 换行'
                : '请先配置模型'
            "
            :disabled="!config || !thread.draft.trim()"
            @click="ask"
          >
            <Icon name="ArrowUp" />
          </button>
        </div>
      </div>
    </div>
    <footer>
      <SelectMenu
        v-if="config"
        compact
        label="模型"
        :model-value="thread.model"
        :options="
          config.models.map((value) => ({
            value,
            label: value,
            icon: 'Sparkles',
            title: value + ' · ' + config!.endpoint,
          }))
        "
        :disabled="!!pending"
        manage-label="模型设置"
        @manage="panel = 'settings'"
        @update:model-value="changeModel"
      />
      <button v-else :disabled="loading" @click="panel = 'settings'">
        <Icon name="Sparkles" />{{ loading ? "正在加载…" : "选择模型"
        }}<Icon name="ChevronUp" />
      </button>
      <button
        class="tools-link"
        v-if="tasks"
        title="知识库、记忆、Python、Skills 和 MCP"
        @click="studio?.tools()"
      >
        <Icon name="Settings" />工具
      </button>
    </footer>
    <AgentSettings
      v-if="panel === 'settings'"
      :config="config"
      @close="panel = undefined"
      @saved="saved"
    />
    <AgentContext
      v-if="panel === 'context' && config"
      :tabs="tabs"
      :preferred="selected"
      :initial="reread ?? attached"
      :refresh="!!reread"
      :model="thread.model"
      :endpoint="config.endpoint"
      @add="add"
      @close="panel = undefined"
    />
    <AgentReview
      v-if="panel === 'review' && latest"
      :turn="latest"
      :tabs="tabs"
      :blocked="blocked"
      @close="panel = undefined"
      @done="completed"
      @recheck="recheck(latest)"
    />
  </div>
</template>
<style scoped>
.agent {
  --dock-size: 340px;
  width: var(--dock-size);
  flex: none;
  display: flex;
  flex-direction: column;
  background: var(--side);
  border-left: 1px solid var(--line);
}
.title,
.intro,
.row,
.standalone,
.quote > div,
.compose [role="alert"],
.history > div {
  display: flex;
  align-items: center;
}
.title {
  height: 32px;
  flex: none;
  padding: 0 10px 0 16px;
  font-weight: 500;
}
.views {
  display: flex;
  height: 100%;
  margin-right: auto;
  gap: 16px;
}
.views button {
  color: var(--muted);
  font-weight: 400;
  border-radius: 0;
  position: relative;
}
.views button[aria-pressed="true"] {
  color: var(--ink);
  font-weight: 500;
}
.views button::after {
  content: "";
  height: 2px;
  position: absolute;
  bottom: -1px;
  inset-inline: 0;
  background: var(--brand);
  transform: scaleX(0);
}
.views button[aria-pressed="true"]::after {
  transform: scaleX(1);
}
.title button {
  position: relative;
}
.title button[aria-pressed="true"]:not(.views button) {
  color: var(--accent);
}
.busy {
  position: absolute;
  right: 3px;
  top: 4px;
  border-radius: 50%;
  width: 7px;
  height: 7px;
  background: var(--accent);
  box-shadow: 0 0 0 2px var(--side);
}
.chat-view {
  display: flex;
  flex-direction: column;
  min-height: 0;
  flex: 1;
}
.tools-link {
  flex: none;
  margin-left: auto;
}
footer > .picker {
  min-width: 0;
  overflow: hidden;
}
.title button {
  height: 30px;
}
.chat,
.history {
  overflow: auto;
  flex: 1;
  min-height: 0;
  padding: 20px 16px;
  line-height: 1.7;
  overflow-wrap: anywhere;
  user-select: text;
}
.intro {
  gap: 10px;
  align-items: start;
}
.intro img {
  margin-top: 2px;
}
.intro button {
  margin-top: 14px;
  background: var(--white);
  gap: 7px;
}
small {
  display: block;
  color: var(--muted);
  font-size: 12px;
  margin-top: 6px;
}
.turn + .turn,
.turn + .question {
  margin-top: 24px;
}
.question {
  background: #ebe9e2;
  padding: 8px 13px;
  width: fit-content;
  max-width: 100%;
  margin: 0 0 22px auto;
  border-radius: 10px;
  white-space: pre-wrap;
}
:global(.dark .agent .question) {
  background: var(--hover);
}
details {
  font-size: 12px;
  margin-top: 4px;
}
summary {
  cursor: pointer;
  color: var(--muted);
}
.history {
  padding: 10px;
}
.history > small {
  margin: 0 8px 10px;
}
.history button:first-child {
  flex: 1;
  display: block;
  text-align: left;
  padding: 6px 8px;
  height: auto;
}
.history span,
.history small,
.quote span,
.quote small {
  display: block;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.history small {
  margin: 0;
}
.history [aria-current="true"] {
  background: var(--selected);
  color: var(--accent);
}
.compose {
  margin: 12px;
  padding: 12px;
  border-radius: 10px;
  background: var(--white);
  border: 1px solid #d8d6cc;
  max-height: 58%;
  overflow: auto;
}
:global(.dark .agent .compose) {
  border-color: var(--border);
}
.compose:has(textarea:focus) {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--selected);
}
.compose [role="alert"] {
  gap: 6px;
  font-size: 13px;
  margin: 0 0 8px;
  overflow-wrap: anywhere;
}
textarea {
  font: inherit;
  line-height: 21px;
  color: inherit;
  caret-color: var(--accent);
  display: block;
  width: 100%;
  resize: none;
  padding: 0;
  background: transparent;
  border: 0;
  outline: none;
}
textarea::placeholder {
  color: var(--muted);
}
.compose > textarea {
  margin-bottom: 5px;
  min-height: 42px;
  max-height: 15vh;
  field-sizing: content;
}
.quote {
  border-bottom: 1px solid var(--line);
  padding-bottom: 8px;
  margin-bottom: 10px;
}
.quote > div {
  font-size: 12px;
  color: var(--accent);
  justify-content: space-between;
}
.quote textarea {
  font:
    13px/1.5 "Cascadia Mono",
    Consolas,
    monospace;
  padding: 4px;
  background: var(--selected);
  border-radius: 5px;
}
.quote textarea:focus {
  outline: 1px solid var(--accent);
}
.quote button {
  height: 24px;
}
.aliases {
  list-style: none;
  padding: 0;
  max-height: 65px;
  overflow: auto;
  margin: 4px 0;
  font-size: 12px;
  line-height: 21px;
}
.aliases li {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.row {
  gap: 5px;
  color: var(--muted);
}
.row > .picker {
  min-width: 0;
}
.read,
.follow button,
.summary {
  padding: 0 6px;
  gap: 5px;
  font-size: 13px;
  white-space: nowrap;
}
.read,
.follow button {
  flex: none;
}
.read:enabled,
.follow button.secondary {
  color: var(--accent);
}
.read :deep(:is(i, svg)),
.follow :deep(:is(i, svg)),
.summary :deep(:is(i, svg)) {
  width: 15px;
  height: 15px;
}
.summary {
  padding: 0;
  min-width: 0;
}
.follow {
  display: flex;
  gap: 8px;
  margin-top: 12px;
  align-items: center;
  justify-content: space-between;
  color: var(--muted);
}
.follow .secondary {
  margin-left: auto;
  padding: 0 10px;
}
.report {
  margin-top: 14px;
  border-top: 1px solid var(--line);
  font-size: 13px;
}
.report > div {
  margin-top: 8px;
}
.report small {
  margin: 0;
}
.report .failure {
  color: var(--warn);
}
.standalone {
  gap: 6px;
  font-size: 13px;
  padding: 0 6px;
}
.row .send {
  margin-left: auto;
  min-width: 30px;
  height: 30px;
  color: var(--white);
  background: var(--brand);
  border-radius: 7px;
}
.row .send:hover:enabled {
  background: var(--accent);
}
.row .send:disabled {
  color: var(--disabledInk);
  background: var(--disabled);
}
footer {
  padding: 0 10px;
}
footer > button {
  font-size: 13px;
  height: 28px;
  padding: 0 6px;
  gap: 6px;
}
footer :deep(.location i:first-child),
footer > button i:first-child {
  color: var(--brand);
}
footer :deep(.location) {
  font-size: 12px;
}
footer :deep(:is(i, svg)) {
  height: 15px;
  width: 15px;
}
@media (max-width: 1200px) {
  .agent {
    --dock-size: 302px;
  }
  .chat {
    padding: 14px 10px;
  }
}
</style>
