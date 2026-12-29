<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref } from "vue";
import { pathOf, treeRows, type Catalog } from "./connections";
import Icon from "./Icon.vue";

const props = defineProps<{
  catalog: Catalog;
  createFolder: (parent: number, name: string) => Promise<number>;
}>();
const selected = defineModel<number>({ required: true });
const folders = computed(() =>
  treeRows(props.catalog).map((row) => ({
    folder: row.folder!,
    depth: row.depth,
  })),
);
const label = computed(
  () =>
    props.catalog.folders.find((f) => f[0] === selected.value)?.[2] ??
    "Sessions",
);
const picker = ref<HTMLElement>();
const trigger = ref<HTMLButtonElement>();
const nameInput = ref<HTMLInputElement>();
const open = ref(false);
const creating = ref(false);
const name = ref("");
const error = ref("");
const pending = ref(false);
const position = ref({});

function place() {
  if (!open.value || !trigger.value) return;
  const r = trigger.value.getBoundingClientRect();
  const below = innerHeight - r.bottom - 14;
  const above = r.top - 14;
  const flip =
    below < Math.min(250, folders.value.length * 32 + 56) && above > below;
  position.value = {
    right: innerWidth - r.right + "px",
    width: Math.min(Math.max(274, r.width), r.right - 8) + "px",
    maxHeight: Math.max(80, flip ? above : below) + "px",
    ...(flip
      ? { bottom: innerHeight - r.top + 6 + "px" }
      : { top: r.bottom + 6 + "px" }),
  };
}
function outside(event: Event) {
  if (!picker.value?.contains(event.target as Node)) close(false);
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
  if (restore) trigger.value?.focus();
}
async function show() {
  open.value = true;
  place();
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("focusin", outside, true);
  window.addEventListener("resize", place);
  window.addEventListener("scroll", place, true);
  await nextTick();
  const current = picker.value?.querySelector<HTMLButtonElement>(
    '[aria-selected="true"]',
  );
  current?.focus({ preventScroll: true });
  current?.scrollIntoView({ block: "nearest" });
}
function navigate(event: KeyboardEvent) {
  if (event.key === "Escape" && open.value) {
    event.preventDefault();
    event.stopPropagation();
    close();
    return;
  }
  if (
    creating.value ||
    !["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)
  )
    return;
  event.preventDefault();
  if (!open.value) return void show();
  const options = Array.from(
    picker.value!.querySelectorAll<HTMLButtonElement>(".menu button"),
  );
  const index = options.indexOf(event.target as HTMLButtonElement);
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? options.length - 1
        : (index + (event.key === "ArrowUp" ? -1 : 1) + options.length) %
          options.length;
  options[next]?.focus();
}
async function create() {
  if (pending.value) return;
  pending.value = true;
  try {
    if (!name.value.trim()) throw "请填写文件夹名称";
    selected.value = await props.createFolder(
      selected.value,
      name.value.trim(),
    );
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
  <div ref="picker" class="picker" @keydown="navigate">
    <span id="location-label">保存位置</span>
    <button
      ref="trigger"
      type="button"
      class="location"
      aria-labelledby="location-label location-name"
      :title="pathOf(catalog, selected)"
      :aria-expanded="open"
      aria-haspopup="listbox"
      @click="open ? close() : show()"
    >
      <Icon name="Folder" /><span id="location-name">{{ label }}</span
      ><Icon :name="open ? 'ChevronUp' : 'ChevronDown'" />
    </button>
    <div v-if="open" class="menu locations" :style="position">
      <template v-if="!creating">
        <div role="listbox" aria-label="保存位置">
          <button
            v-for="{ folder: f, depth } in folders"
            :key="f[0]"
            type="button"
            role="option"
            :aria-selected="selected === f[0]"
            :tabindex="selected === f[0] ? 0 : -1"
            :style="{ marginLeft: Math.min(96, depth * 16) + 'px' }"
            :title="pathOf(catalog, f[0])"
            @click="
              selected = f[0];
              close();
            "
          >
            <Icon name="Folder" /><span>{{ f[2] }}</span
            ><Icon v-if="selected === f[0]" name="Check" />
          </button>
        </div>
        <button
          type="button"
          class="add"
          @click="
            creating = true;
            nextTick(() => nameInput?.focus());
          "
        >
          <Icon name="FolderPlus" />新建文件夹
        </button>
      </template>
      <div v-else class="create">
        <span :title="pathOf(catalog, selected)"
          >在「{{ label }}」中新建文件夹</span
        >
        <div>
          <input
            ref="nameInput"
            v-model="name"
            aria-label="文件夹名称"
            placeholder="文件夹名称"
            :disabled="pending"
            @keydown.enter.prevent.stop="!$event.isComposing && create()"
          />
          <button
            type="button"
            class="primary"
            :disabled="pending"
            @click="create"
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
  max-height: 192px;
}
.locations [role="option"] {
  width: -webkit-fill-available;
  gap: 10px;
}
.locations [aria-selected="true"] {
  color: var(--accent);
  background: var(--selected);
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
</style>
