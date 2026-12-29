<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted, nextTick } from "vue";
import Icon from "./Icon.vue";
import SegmentedControl from "./SegmentedControl.vue";
import { prefs, storageError } from "./appearance";
import {
  type Action,
  groups,
  defaults,
  invalid,
  chord,
  display,
  conflict,
  conflicts,
} from "./keys";

const query = ref(""),
  filter = ref<"all" | "changed" | "empty">("all"),
  recording = ref(false),
  editing = ref<Action>(),
  draft = ref(""),
  error = ref(""),
  exact = ref("");
const list = ref<HTMLElement>();
const visible = computed(() =>
  groups
    .map((g) => ({
      ...g,
      actions: g.actions.filter((a) => {
        const k = prefs.bindings[a.id],
          q = query.value.trim().toLowerCase().replaceAll(" ", "");
        return (
          (filter.value === "all" ||
            (filter.value === "changed" ? k !== a.key : !k)) &&
          (exact.value
            ? k === exact.value
            : (a.name + g.title + display(k) + k).toLowerCase().includes(q))
        );
      }),
    }))
    .filter((g) => g.actions.length),
);
const other = computed(() =>
  editing.value ? conflicts(editing.value, draft.value, prefs.bindings) : [],
);
const warning = computed(() => /^Ctrl\+[ADLRWZ]$/.test(draft.value));
function cancel() {
  editing.value = undefined;
  recording.value = false;
  draft.value = error.value = "";
}
function start(a: Action) {
  cancel();
  editing.value = a;
  nextTick(() =>
    list.value?.querySelector(".editing")?.scrollIntoView({ block: "nearest" }),
  );
}
function apply(replace = false) {
  const a = editing.value;
  if (!a || error.value || !draft.value || (other.value.length && !replace))
    return;
  for (const item of other.value) prefs.bindings[item.id] = "";
  prefs.bindings[a.id] = draft.value;
  cancel();
}
function reset(a: Action) {
  if (a.key && conflict(a, a.key, prefs.bindings)) {
    start(a);
    draft.value = a.key;
  } else {
    cancel();
    prefs.bindings[a.id] = a.key;
  }
}
function record() {
  const was = recording.value;
  cancel();
  recording.value = !was;
  if (!was) query.value = exact.value = "";
}
function capture(e: KeyboardEvent) {
  if (!recording.value && !editing.value) return;
  if (
    e.key === "Enter" &&
    (e.target as Element)?.closest?.(".conflict button,.ops button")
  )
    return;
  if (e.key === "Tab" && !e.ctrlKey && !e.altKey) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (e.repeat || e.isComposing) return;
  if (e.key === "Escape") {
    cancel();
    return;
  }
  const key = chord(e);
  if (!key) return;
  if (recording.value) {
    query.value = display(key);
    exact.value = key;
    filter.value = "all";
    cancel();
  } else if (editing.value) {
    if (key === "Enter" && draft.value) {
      apply();
      return;
    }
    error.value = invalid(key, editing.value.scope);
    draft.value = key;
  }
}
onMounted(() => window.addEventListener("keydown", capture, true));
onUnmounted(() => window.removeEventListener("keydown", capture, true));
defineExpose({
  reset() {
    cancel();
    prefs.bindings = { ...defaults };
  },
});
</script>
<template>
  <div class="tools">
    <label
      ><Icon name="Search" /><input
        type="search"
        aria-label="搜索功能或快捷键"
        v-model="query"
        @focus="cancel"
        @input="exact = ''"
        :placeholder="recording ? '按下要查找的组合键…' : '搜索功能或快捷键'"
    /></label>
    <button :aria-pressed="recording" @click="record">
      <Icon name="Keyboard" />{{ recording ? "取消录制" : "录制按键" }}
    </button>
  </div>
  <div class="filters" @click="cancel">
    <SegmentedControl
      v-model="filter"
      :options="{ all: '全部', changed: '已修改', empty: '未绑定' }"
      label="筛选快捷键"
    />
    <span v-if="recording">按 Esc 取消</span>
  </div>
  <p v-if="storageError" role="alert">{{ storageError }}</p>
  <div class="key-list" ref="list">
    <div v-for="g in visible" :key="g.title">
      <h3>{{ g.title }}</h3>
      <div
        v-for="a in g.actions"
        :key="a.id"
        class="key-row"
        :class="{ editing: editing?.id === a.id }"
      >
        <button
          class="bind"
          :aria-label="'编辑快捷键，' + a.name"
          @click="start(a)"
        >
          <span
            >{{ a.name
            }}<small
              v-if="prefs.bindings[a.id] !== a.key"
              title="已修改"
            ></small
          ></span>
          <template v-if="editing?.id === a.id && !draft"
            >请按下新的快捷键…</template
          >
          <template v-else-if="editing?.id !== a.id && !prefs.bindings[a.id]"
            >未绑定</template
          >
          <template v-else
            ><kbd
              v-for="k in display(
                editing?.id === a.id ? draft : prefs.bindings[a.id],
              ).split('+')"
              :key="k"
              >{{ k }}</kbd
            ></template
          >
        </button>
        <div class="ops" v-if="editing?.id === a.id">
          <button
            title="确认"
            aria-label="确认"
            :disabled="!!error || !draft || !!other.length"
            @click="apply()"
          >
            <Icon name="Check" />
          </button>
          <button title="取消" aria-label="取消" @click="cancel">
            <Icon name="X" />
          </button>
        </div>
        <div v-else class="ops">
          <button
            v-if="prefs.bindings[a.id]"
            title="清除绑定"
            :aria-label="'清除绑定，' + a.name"
            @click="
              cancel();
              prefs.bindings[a.id] = '';
            "
          >
            <Icon name="X" />
          </button>
          <button
            v-if="prefs.bindings[a.id] !== a.key"
            title="恢复默认"
            :aria-label="'恢复默认，' + a.name"
            @click="reset(a)"
          >
            <Icon name="RotateCw" />
          </button>
        </div>
        <template v-if="editing?.id === a.id">
          <div
            class="conflict"
            v-if="error || other.length || warning"
            role="status"
          >
            <span v-if="error">{{ error }}</span>
            <template v-else-if="other.length"
              >已用于「{{ other.map((a) => a.name).join("、") }}」<button
                @click="apply(true)"
              >
                替换原绑定
              </button></template
            >
            <span v-else>绑定后，终端将无法接收此组合键。</span>
          </div>
        </template>
      </div>
    </div>
    <div class="empty" v-if="!visible.length">
      <Icon name="SearchX" />{{
        query ? "没有匹配的快捷键" : "此筛选下暂无快捷键"
      }}<button
        @click="
          cancel();
          exact = query = '';
          filter = 'all';
        "
      >
        查看全部
      </button>
    </div>
  </div>
</template>
<style scoped>
.tools,
.filters,
.tools label,
.key-row,
.ops,
.conflict,
.empty {
  display: flex;
  align-items: center;
}
.tools,
.filters {
  margin: 0 28px 12px;
  gap: 10px;
}
.tools label,
.tools button {
  height: 34px;
  gap: 8px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  color: var(--muted);
}
.tools label {
  margin: 0;
}
.tools label,
input {
  flex: 1;
  min-width: 0;
}
input,
input:focus {
  outline: none;
  color: var(--ink);
  box-shadow: none;
  margin: 0;
  padding: 0;
  border: 0;
  height: 30px;
}
.tools label:focus-within,
.tools button[aria-pressed="true"] {
  border-color: var(--accent);
  color: var(--accent);
}
.filters {
  color: var(--muted);
  font-size: 12px;
  margin-bottom: 6px;
}
.segments {
  width: 222px;
}
.segments :deep(button) {
  height: 26px;
}
.key-list {
  overflow: auto;
  padding: 0 16px 28px 28px;
  scrollbar-gutter: stable;
  flex: 1;
}
h3 {
  font-size: 14px;
  margin: 17px 0 4px;
  padding: 0 8px 9px;
  border-bottom: 1px solid var(--line);
  font-weight: 600;
}
.key-row {
  border-radius: 6px;
  flex-wrap: wrap;
  color: var(--muted);
  font-size: 13px;
}
.key-row:is(:hover, :focus-within) {
  background: var(--hover);
}
.key-row.editing {
  background: var(--selected);
  color: var(--accent);
}
.bind {
  flex: 1;
  gap: 4px;
  padding-left: 8px;
  height: 39px;
}
.bind:hover:enabled {
  background: none;
}
.bind span {
  font-size: 14px;
  margin-right: auto;
  color: var(--ink);
}
small {
  display: inline-block;
  margin-left: 8px;
  width: 6px;
  height: 6px;
  background: var(--brand);
  border-radius: 50%;
  vertical-align: middle;
}
kbd {
  font:
    12px "Segoe UI",
    sans-serif;
  color: var(--ink);
  line-height: 20px;
  padding: 0 6px;
  min-width: 22px;
  background: var(--white);
  border: 1px solid var(--line);
  border-bottom: 2px solid var(--border);
  border-radius: 5px;
}
.ops {
  width: 68px;
  padding-left: 4px;
  opacity: 0;
  pointer-events: none;
}
.key-row:is(:hover, :focus-within, .editing) .ops {
  opacity: 1;
  pointer-events: auto;
}
.ops button:hover:enabled {
  background: var(--white);
  color: var(--accent);
}
.ops :deep(svg),
.ops i {
  width: 15px;
  height: 15px;
}
.conflict {
  flex-basis: 100%;
  padding: 0 10px 8px;
  gap: 10px;
  color: var(--warn);
}
.conflict button,
.empty button {
  color: var(--accent);
  padding: 0 8px;
}
.empty {
  justify-content: center;
  flex-direction: column;
  gap: 10px;
  color: var(--muted);
  padding: 48px 0;
}
p {
  margin: 0 28px;
}
@media (max-width: 840px) {
  .tools,
  .filters {
    margin-inline: 18px;
  }
  .key-list {
    padding-inline: 12px 0;
  }
}
</style>
