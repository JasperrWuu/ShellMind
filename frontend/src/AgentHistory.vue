<script setup lang="ts">
import { ref, watch, computed } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { Session } from "./terminal";
import type { Target, History } from "./agentServices";
import type { Resource } from "./agentPreview";
import { describe } from "./agent";
import AgentSheet from "./AgentSheet.vue";
const props = defineProps<{ tabs: Session[]; current?: Session }>();
const emit = defineEmits<{ close: []; attach: [file: Resource] }>();
const tabs = computed(() =>
  props.tabs.filter((t) => t.profile.config.kind !== "RDP" && t.attempt()),
);
const session = ref(
  tabs.value.find((t) => t === props.current)?.id ?? tabs.value[0]?.id,
);
const attempts = ref<{ target: Target; live: boolean; high: number }[]>([]);
const attempt = ref(0),
  query = ref(""),
  busy = ref(false),
  error = ref(""),
  page = ref<History>(),
  cursor = ref<(number | null)[]>([null]);
let serial = 0;
const text = computed(
  () => page.value?.entries.map((e) => e.text).join("") || "",
);
const label = computed(() => {
  const tab = tabs.value.find((t) => t.id === session.value);
  return (
    (tab ? describe(tab) : "已关闭") + " · 第 " + attempt.value + " 次连接"
  );
});
async function read(dir = "refresh") {
  const id = ++serial;
  busy.value = true;
  error.value = "";
  const next =
    dir === "older"
      ? [...cursor.value, page.value!.nextCursor]
      : dir === "newer"
        ? cursor.value.slice(0, -1)
        : [null];
  try {
    const data = await invoke<History>("get_session_history", {
      query: {
        target: { session: session.value, attempt: attempt.value },
        query: query.value,
        cursor: next.at(-1),
        until: dir === "refresh" ? undefined : page.value?.highWatermark,
        limit: 64,
      },
    });
    if (id === serial) {
      page.value = data;
      cursor.value = next;
    }
  } catch (e) {
    if (id === serial) {
      error.value = String(e);
      page.value = undefined;
    }
  } finally {
    if (id === serial) busy.value = false;
  }
}
watch(
  session,
  async (value) => {
    const id = ++serial;
    page.value = undefined;
    attempts.value = [];
    error.value = "";
    if (!value) return;
    try {
      const items = await invoke<typeof attempts.value>("history_attempts", {
        session: value,
      });
      if (id !== serial) return;
      attempts.value = items.sort(
        (a, b) => b.target.attempt - a.target.attempt,
      );
      attempt.value = items[0]?.target.attempt || 0;
      if (attempt.value) await read();
      else error.value = "本会话暂无历史。";
    } catch (e) {
      if (id === serial) error.value = String(e);
    }
  },
  { immediate: true },
);
</script>
<template>
  <AgentSheet title="会话历史" icon="History" @close="emit('close')">
    <div class="sheet-line">
      <select
        class="tool-field"
        aria-label="选择会话"
        v-model="session"
        :disabled="busy"
      >
        <option v-for="t in tabs" :key="t.id" :value="t.id">
          {{ describe(t) }}
        </option>
      </select>
      <select
        class="tool-field"
        aria-label="选择连接轮次"
        v-model="attempt"
        @change="read()"
        :disabled="busy"
      >
        <option
          v-for="a of attempts"
          :key="a.target.attempt"
          :value="a.target.attempt"
        >
          第 {{ a.target.attempt }} 次 · {{ a.live ? "在线" : "断开" }}
        </option>
      </select>
    </div>
    <form class="sheet-line" @submit.prevent="read()">
      <input
        type="search"
        v-model="query"
        placeholder="输入关键词，回车检索"
        class="tool-field"
        @input="page = undefined"
        :disabled="busy"
      /><button class="secondary" :disabled="busy || !attempt">查询最新</button>
    </form>
    <p class="sheet-note">
      按输出帧分页。自动遮盖可能遗漏敏感内容，请先核对再引用。
    </p>
    <small v-if="error" role="alert">{{ error }}</small>
    <template v-if="page">
      <small v-if="page.gaps.length">记录存在缺口 {{ page.gaps }}</small>
      <pre tabindex="0">{{ text || "本页无匹配内容" }}</pre>
      <div class="sheet-line">
        <small
          >第 {{ cursor.length }} 页 · 截至帧 {{ page.highWatermark }}</small
        ><button
          class="quiet"
          :disabled="busy || !page.hasMore"
          @click="read('older')"
        >
          更早</button
        ><button
          class="quiet"
          :disabled="busy || cursor.length === 1"
          @click="read('newer')"
        >
          较新
        </button>
      </div>
    </template>
    <template #actions
      ><small>{{ busy ? "正在读取…" : label }}</small
      ><button @click="emit('close')">关闭</button
      ><button
        class="primary"
        :disabled="busy || !text"
        @click="emit('attach', { name: label, text })"
      >
        引用本页
      </button></template
    >
  </AgentSheet>
</template>
