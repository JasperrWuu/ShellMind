<script setup lang="ts">
import { onMounted, ref, nextTick } from "vue";
import Icon from "./Icon.vue";
import { prefs, storageError } from "./appearance";
import { validCommand, type Quick } from "./keys";
import { cardKeys } from "./cardKeys";
const props = defineProps<{ slot: number }>();
const emit = defineEmits<{ close: [] }>();
const modal = ref<HTMLDialogElement>(),
  index = ref(-1);
const blank = (): Quick => ({ name: "", text: "", description: "" });
const draft = ref(blank());
function edit(i: number) {
  index.value = i;
  draft.value = { ...(prefs.commands[i] ?? blank()) };
  if (i >= 0)
    nextTick(() =>
      modal.value?.querySelector<HTMLInputElement>("input[type=text]")?.focus(),
    );
}
function back() {
  if (props.slot === -1 && index.value >= 0) edit(-1);
  else emit("close");
}
function save() {
  if (!validCommand(draft.value)) return;
  prefs.commands[index.value] = {
    ...draft.value,
    name: draft.value.name.trim(),
    description: draft.value.description.trim(),
  };
  emit("close");
}
function remove() {
  prefs.commands[index.value] = null;
  back();
}
onMounted(() => {
  edit(props.slot);
  modal.value?.showModal();
});
</script>
<template>
  <dialog
    ref="modal"
    class="quick-dialog"
    :class="{ overview: index < 0 }"
    aria-labelledby="quick-heading"
    @cancel.prevent="back"
    @keydown="cardKeys"
  >
    <h2 id="quick-heading">
      <Icon name="Keyboard" />{{ index < 0 ? "快捷命令" : "编辑快捷命令"
      }}<button @click="emit('close')" aria-label="关闭">
        <Icon name="X" />
      </button>
    </h2>
    <template v-if="index < 0">
      <div class="slots">
        <button
          v-for="(c, i) in prefs.commands"
          :key="i"
          @click="edit(i)"
          :title="c?.description || c?.text"
        >
          <kbd>Alt + {{ (i + 1) % 10 }}</kbd
          ><span :class="{ quiet: !c }">{{ c?.name ?? "未配置" }}</span>
          <small>{{ c?.description || c?.text.split("\n")[0] }}</small><Icon
            :name="c ? 'Pencil' : 'Plus'"
          />
        </button>
      </div>
      <label class="extra"
        ><input
          type="checkbox"
          :checked="!prefs.hideCommands"
          @change="prefs.hideCommands = !prefs.hideCommands"
        />在状态栏显示已配置的命令</label
      >
    </template>
    <form v-else @submit.prevent="save">
      <label
        >命令名称<input
          type="text"
          v-model="draft.name"
          maxlength="32"
          placeholder="查看接口"
          required
          autofocus
      /></label>
      <label
        >命令描述<input
          type="text"
          v-model="draft.description"
          maxlength="120"
          placeholder="可选，简要说明用途"
      /></label>
      <label
        >命令内容<textarea
          v-model="draft.text"
          maxlength="8192"
          spellcheck="false"
          placeholder="每行一条命令，Shift + Enter 换行"
          required
        ></textarea>
      </label>
      <p
        v-if="draft.name.trim() && draft.text.trim() && !validCommand(draft)"
        role="alert"
      >
        请移除制表符或控制字符。
      </p>
      <div class="actions">
        <button
          type="button"
          class="remove"
          v-if="prefs.commands[index]"
          @click="remove"
        >
          <Icon name="Trash2" />删除
        </button>
        <button type="button" class="cancel" @click="back">取消</button>
        <button class="primary" :disabled="!validCommand(draft)">保存</button>
      </div>
    </form>
    <p role="alert" v-if="storageError">{{ storageError }}</p>
  </dialog>
</template>
<style scoped>
dialog {
  max-height: 90vh;
  width: min(464px, 92vw);
}
dialog.overview {
  width: min(548px, 92vw);
}
h2 {
  margin-bottom: 16px;
}
label {
  display: block;
  font-size: 13px;
}
input[type="text"],
textarea {
  display: block;
  width: 100%;
  margin: 7px 0 14px;
  padding: 7px 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  color: var(--ink);
  background: var(--white);
  font-size: 14px;
}
textarea {
  resize: vertical;
  height: clamp(100px, 21vh, 168px);
  max-height: 32vh;
  overflow: auto;
  white-space: pre-wrap;
  font:
    14px/1.6 var(--command-font, Consolas),
    monospace;
  user-select: text;
}
input:focus,
textarea:focus {
  outline: 1px solid var(--accent);
}
input[type="checkbox"] {
  height: 15px;
  width: 15px;
  accent-color: var(--accent);
  margin: 0 8px 0 0;
}
kbd {
  font: 12px "Segoe UI";
  border-radius: 4px;
  background: var(--side);
  padding: 3px 7px;
  color: var(--muted);
  text-align: center;
}
.quiet,
small,
.slots i {
  font-size: 12px;
  color: var(--muted);
}
.extra {
  display: flex;
  align-items: center;
  border-top: 1px solid var(--line);
  padding-top: 14px;
  margin-top: 12px;
}
.remove {
  margin-right: auto;
  color: var(--red);
}
.actions {
  margin-top: 16px;
  gap: 8px;
}
.slots button {
  display: grid;
  grid-template-columns: 58px minmax(0, 1fr) minmax(0, 1.55fr) 18px;
  gap: 20px;
  width: 100%;
  height: 39px;
  text-align: left;
  padding: 0 10px;
}
.slots span,
small {
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.slots button:hover i {
  color: var(--accent);
}
@media (max-height: 600px) {
  dialog {
    padding: 16px 21px;
  }
  h2 {
    margin-bottom: 9px;
  }
  textarea {
    height: 82px;
  }
  .actions {
    margin-top: 9px;
    padding-top: 12px;
  }
  .slots button {
    height: 32px;
  }
}
</style>
