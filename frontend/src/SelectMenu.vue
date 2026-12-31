<script setup lang="ts" generic="T extends string | number">
import { menuKeys } from "./cardKeys";
import { computed, nextTick, onUnmounted, ref } from "vue";
import Icon from "./Icon.vue";

type Choice = {
  value: T;
  label: string;
  title?: string;
  depth?: number;
  icon?: string;
};
const props = defineProps<{
  label: string;
  options: (T | Choice)[];
  disabled?: boolean;
  sidebar?: boolean;
  searchable?: boolean;
  inline?: boolean;
  compact?: boolean;
  manageLabel?: string;
  create?: {
    noun: string;
    copy?: boolean;
    submit: (name: string) => Promise<T> | T;
  };
}>();
const emit = defineEmits<{ open: []; manage: [] }>();
const selected = defineModel<T>({ required: true });
const choices = computed<Choice[]>(() =>
  props.options.map((item) =>
    typeof item === "object" ? item : { value: item, label: String(item) },
  ),
);
const current = computed(() =>
  choices.value.find((item) => item.value === selected.value),
);
const query = ref("");
const filtered = computed(() => {
  const text = query.value.trim().toLowerCase();
  return text
    ? choices.value.filter((item) => item.label.toLowerCase().includes(text))
    : choices.value;
});
const search = ref<HTMLInputElement>();
const picker = ref<HTMLElement>();
const trigger = ref<HTMLButtonElement>();
const nameInput = ref<HTMLInputElement>();
const open = ref(false);
const creating = ref(false);
const name = ref("");
const error = ref("");
const pending = ref(false);
const position = ref({});

function place(event?: Event) {
  if (!open.value || !trigger.value) return;
  if (event?.type === "scroll" && picker.value?.contains(event.target as Node))
    return;
  const r = trigger.value.getBoundingClientRect();
  const below = innerHeight - r.bottom - 14;
  const above = r.top - 14;
  const flip =
    below <
      Math.min(
        250,
        choices.value.length * 32 +
          (props.create || props.searchable ? 56 : 14),
      ) && above > below;
  position.value = {
    ...(props.sidebar || props.compact
      ? { left: r.left + "px" }
      : { right: innerWidth - r.right + "px" }),
    width: props.compact
      ? Math.min(248, innerWidth - r.left - 12) + "px"
      : props.sidebar
        ? "calc(var(--sidebar-width) - 21px)"
        : Math.min(Math.max(props.create ? 274 : 0, r.width), r.right - 8) +
          "px",
    maxHeight: Math.max(80, flip || props.manageLabel ? above : below) + "px",
    ...(flip || props.manageLabel
      ? { bottom: innerHeight - r.top + 6 + "px" }
      : { top: r.bottom + 6 + "px" }),
  };
}
function outside(event: Event) {
  // WebView2 may focus the parent dialog when dragging a native scrollbar.
  // Dismiss on outside presses or keyboard navigation, never on that focus reset.
  if (event.composedPath().includes(picker.value!)) return;
  if (
    event.type === "focusin" &&
    event.target === picker.value?.closest("dialog")
  )
    return;
  close(false);
}
function detach() {
  document.removeEventListener("pointerdown", outside, true);
  document.removeEventListener("focusin", outside, true);
  window.removeEventListener("resize", place);
  window.removeEventListener("scroll", place, true);
}
onUnmounted(detach);
function close(restore = true) {
  if (pending.value) return;
  detach();
  open.value = creating.value = false;
  name.value = error.value = "";
  query.value = "";
  if (restore) trigger.value?.focus();
}
async function show() {
  if (props.disabled) return;
  emit("open");
  open.value = true;
  place();
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("focusin", outside, true);
  window.addEventListener("resize", place);
  window.addEventListener("scroll", place, true);
  await nextTick();
  const active = picker.value?.querySelector<HTMLButtonElement>(
    '[aria-selected="true"]',
  );
  picker.value
    ?.querySelector<HTMLElement>(".locations")
    ?.focus({ preventScroll: true });
  active?.scrollIntoView({ block: "nearest" });
}
function navigate(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (event.target === search.value) {
    if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      picker.value
        ?.querySelector<HTMLButtonElement>('[role="option"]')
        ?.click();
      return;
    }
    if (event.key === "End" || event.key === "Home") return;
  }
  if (event.key === "Escape" && open.value) {
    event.preventDefault();
    event.stopPropagation();
    close();
    return;
  }
  if (
    creating.value ||
    !["ArrowDown", "ArrowUp", "Home", "End", "F4"].includes(event.key)
  )
    return;
  event.preventDefault();
  event.stopPropagation();
  if (!open.value) return void show();
  if (event.key === "F4" || (event.altKey && event.key === "ArrowUp"))
    return close();
  const options = Array.from(
    picker.value!.querySelectorAll<HTMLButtonElement>(".menu button"),
  );
  const index = options.indexOf(event.target as HTMLButtonElement);
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? options.length - 1
        : index < 0
          ? event.key === "ArrowUp"
            ? options.length - 1
            : 0
          : (index + (event.key === "ArrowUp" ? -1 : 1) + options.length) %
            options.length;
  options[next]?.focus();
}
async function addItem() {
  if (!props.create || pending.value) return;
  pending.value = true;
  try {
    if (!name.value.trim()) throw "请填写" + props.create.noun + "名称";
    selected.value = await props.create.submit(name.value.trim());
    pending.value = false;
    close();
  } catch (e) {
    error.value = String(e);
    pending.value = false;
    nextTick(() => nameInput.value?.focus());
  }
}
</script>

<template>
  <div
    ref="picker"
    class="picker"
    :class="{ sidebar, compact }"
    @keydown="navigate"
  >
    <span v-if="!sidebar && !inline && !compact">{{ label }}</span>
    <button
      ref="trigger"
      type="button"
      class="location"
      :aria-label="label + '，' + (current?.label ?? '')"
      :disabled="disabled"
      :class="{ inline }"
      :title="current?.title ?? current?.label"
      :aria-expanded="open"
      aria-haspopup="listbox"
      @click="open ? close() : show()"
    >
      <Icon v-if="sidebar" name="ChevronsUpDown" />
      <Icon v-else-if="current?.icon" :name="current.icon" />
      <span>{{ current?.label ?? selected }}</span>
      <Icon
        v-if="!sidebar"
        :name="open || manageLabel ? 'ChevronUp' : 'ChevronDown'"
      />
    </button>
    <div
      v-if="open"
      class="menu locations"
      tabindex="-1"
      @keydown="menuKeys"
      :style="position"
    >
      <template v-if="!creating">
        <input
          v-if="searchable"
          ref="search"
          v-model="query"
          class="filter"
          :placeholder="'搜索' + label"
          :aria-label="'搜索' + label"
          spellcheck="false"
        />
        <p v-if="!filtered.length">无匹配项</p>
        <div role="listbox" tabindex="-1" :aria-label="label">
          <button
            v-for="item in filtered"
            :key="item.value"
            type="button"
            role="option"
            :aria-selected="selected === item.value"
            :tabindex="selected === item.value ? 0 : -1"
            :style="{ marginLeft: Math.min(96, (item.depth ?? 0) * 16) + 'px' }"
            :title="item.title ?? item.label"
            :data-value="item.value"
            @click="
              selected = item.value;
              close();
            "
          >
            <Icon v-if="item.icon" :name="item.icon" /><span>{{
              item.label
            }}</span
            ><Icon v-if="selected === item.value" name="Check" />
          </button>
        </div>
        <button
          type="button"
          v-if="sidebar || manageLabel"
          class="add manage"
          @click="
            close();
            emit('manage');
          "
        >
          <Icon :name="manageLabel ? 'Settings' : 'FolderOpen'" />{{
            manageLabel || "管理仓库"
          }}
        </button>
        <button
          type="button"
          v-if="create"
          class="add"
          @click="
            creating = true;
            nextTick(() => nameInput?.focus());
          "
        >
          <Icon :name="create.copy ? 'Plus' : 'FolderPlus'" />新建{{
            create.noun
          }}
        </button>
      </template>
      <div v-else-if="create" class="create">
        <span :title="current?.title">{{
          create.copy
            ? "复制「" + current?.label + "」的配色"
            : "在「" + current?.label + "」中新建" + create.noun
        }}</span>
        <div>
          <input
            ref="nameInput"
            v-model="name"
            :aria-label="create.noun + '名称'"
            :placeholder="create.noun + '名称'"
            :disabled="pending"
            @keydown.enter.prevent.stop="!$event.isComposing && addItem()"
          />
          <button
            type="button"
            class="primary"
            :disabled="pending"
            @click="addItem"
          >
            创建
          </button>
        </div>
        <p role="alert" v-if="error">{{ error }}</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.picker {
  min-width: 0;
  font-size: 13px;
  font-weight: 500;
  line-height: 18px;
}
.picker button,
.create input {
  font-size: 14px;
  font-weight: 400;
  gap: 8px;
}
.picker span {
  display: block;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.location span,
.locations button span {
  margin-right: auto;
}
.location,
.create input {
  width: 100%;
  height: 34px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--white);
}
.location {
  margin-top: 7px;
}
.location.inline {
  margin: 0;
}
.filter {
  height: 32px;
  flex: none;
  padding: 0 9px;
  margin: 0 0 4px;
  border-bottom: 1px solid var(--line);
  font-size: 14px;
  outline: none;
}
.location:hover:enabled {
  background: var(--white);
  border-color: var(--muted);
}
.location[aria-expanded="true"],
.location:focus-visible,
.create input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--selected);
}
.location i {
  color: var(--muted);
}
.picker i,
.picker :deep(svg) {
  width: 16px;
  height: 16px;
}
.locations {
  display: flex;
  flex-direction: column;
  font-weight: 400;
  overflow: auto;
  border-radius: 8px;
}
[role="listbox"] {
  overflow: auto;
  overscroll-behavior: contain;
  outline: none;
  max-height: 192px;
}
.locations [role="option"] {
  width: -webkit-fill-available;
  gap: 10px;
}

.locations .add {
  flex: none;
  margin-top: 5px;
  border-top: 1px solid var(--line);
  color: var(--accent);
}
.create {
  padding: 6px;
}
.create div {
  display: flex;
  gap: 8px;
  margin-top: 8px;
}
.create input {
  min-width: 0;
}
.create button {
  width: auto;
  flex: none;
}
.create p {
  color: var(--red);
  margin: 6px 0 0;
}

.location:disabled {
  background: var(--disabled);
  color: var(--disabledInk);
}
.picker.sidebar {
  flex: 1;
  min-width: 0;
}
.sidebar .location,
.compact .location {
  margin: 0;
  height: 28px;
  gap: 6px;
  padding: 0 6px;
  font-size: 13px;
  background: transparent;
  border: 0;
  box-shadow: none;
}
.compact .location {
  width: fit-content;
  max-width: 100%;
}
.compact [role="option"][aria-selected="true"] {
  color: var(--accent);
  background: var(--selected);
}
.compact .location:is(:hover:enabled, :focus-visible, [aria-expanded="true"]),
.sidebar .location:is(:hover, :focus-visible, [aria-expanded="true"]) {
  background: var(--hover);
}
.compact .location:focus-visible,
.sidebar .location:focus-visible {
  outline: 1px solid var(--accent);
}
.locations [role="option"]:hover:enabled {
  background: var(--hover);
}
.locations [role="option"][aria-selected="true"] i:last-child {
  color: var(--accent);
}
</style>
