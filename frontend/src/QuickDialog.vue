<script setup lang="ts">
import { onMounted, ref, watch, nextTick } from "vue";
import Icon from "./Icon.vue";
import { prefs, storageError } from "./appearance";
import { validCommand, type Quick } from "./keys";
import { address } from "./connections";
import type { Session } from "./terminal";
const props = defineProps<{
  slot?: number;
  plan?: { command: Quick; members: { tab: Session }[] };
}>();
const emit = defineEmits<{ close: []; run: [] }>();
const modal = ref<HTMLDialogElement>(),
  index = ref(-1),
  clearing = ref(false);
const blank = () => ({
  name: "",
  text: "",
  delay: 300,
  enter: true,
  confirm: false,
});
const draft = ref<Quick>(blank());
watch(
  () => draft.value.text,
  (text) => {
    if (text.includes("\n")) draft.value.enter = true;
  },
);
function edit(i: number) {
  index.value = i;
  clearing.value = false;
  draft.value = { ...(prefs.commands[i] ?? blank()) };
  if (i >= 0)
    nextTick(() =>
      modal.value?.querySelector<HTMLInputElement>("input[type=text]")?.focus(),
    );
}
function close() {
  if (props.slot === -1 && index.value !== -1) edit(-1);
  else emit("close");
}
function save() {
  if (!validCommand(draft.value)) return;
  prefs.commands[index.value] = {
    ...draft.value,
    name: draft.value.name.trim(),
  };
  close();
}
function clear() {
  if (!clearing.value) {
    clearing.value = true;
    return;
  }
  prefs.commands[index.value] = null;
  close();
}
onMounted(() => {
  edit(props.slot ?? -1);
  modal.value?.showModal();
});
</script>
<template>
  <dialog
    class="quick-dialog"
    ref="modal"
    @cancel.prevent="close"
    aria-labelledby="quick-heading"
  >
    <h2 id="quick-heading">
      <Icon :name="plan ? 'SquareTerminal' : 'Keyboard'" />{{
        plan ? "确认发送快捷命令" : index < 0 ? "快捷命令" : "编辑快捷命令"
      }}<button @click="emit('close')" aria-label="关闭">
        <Icon name="X" />
      </button>
    </h2>
    <template v-if="plan">
      <div class="targets">
        发送到 {{ plan.members.length }} 个会话
        <div v-for="{ tab } in plan.members" :key="tab.id">
          {{ tab.label }} · {{ address(tab.profile.config) }}
        </div>
      </div>
      <pre>{{ plan.command.text }}</pre>
      <p>
        {{ plan.command.enter ? "逐行发送并回车" : "只输入文本，不回车"
        }}<template v-if="plan.command.text.includes('\n')">
          · 间隔 {{ plan.command.delay }} ms</template
        >
      </p>
      <div class="actions">
        <button class="cancel" autofocus @click="close">取消</button
        ><button class="primary" @click="emit('run')">确认发送</button>
      </div>
    </template>
    <template v-else-if="index === -1">
      <div class="slots">
        <button v-for="(c, i) in prefs.commands" :key="i" @click="edit(i)">
          <kbd>Alt + {{ (i + 1) % 10 }}</kbd
          ><span :class="{ quiet: !c }">{{ c?.name || "未配置" }}</span>
          <small v-if="c">{{
            c.text.includes("\n")
              ? c.text.trimEnd().split("\n").length + " 行命令"
              : c.text
          }}</small>
          <Icon :name="c ? 'Pencil' : 'Plus'" />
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
        >名称 <kbd>Alt + {{ (index + 1) % 10 }}</kbd>
        <input
          type="text"
          v-model="draft.name"
          maxlength="32"
          placeholder="例如：查看接口"
          autofocus
          required
      /></label>
      <label
        >命令内容<textarea
          v-model="draft.text"
          maxlength="8192"
          spellcheck="false"
          placeholder="每行输入一条命令"
          required
        ></textarea>
      </label>
      <p>命令以明文保存在本机仓库，请勿填写密码或密钥。</p>
      <label class="option"
        ><input
          type="checkbox"
          v-model="draft.enter"
          :disabled="draft.text.includes('\n')"
        />自动发送回车</label
      >
      <label class="option"
        ><input
          type="checkbox"
          :checked="draft.confirm || draft.text.includes('\n')"
          @change="draft.confirm = !draft.confirm"
          :disabled="draft.text.includes('\n')"
        />执行前确认</label
      >
      <template v-if="draft.text.includes('\n')">
        <label class="option"
          >行间延迟<input
            type="number"
            min="0"
            max="60000"
            v-model.number="draft.delay"
          />
          ms</label
        >
        <p>多行命令将逐行回车，发送前需确认。</p>
      </template>
      <p
        v-if="draft.name.trim() && draft.text.trim() && !validCommand(draft)"
        role="alert"
      >
        请检查延迟范围（0–60000 ms）并移除制表符或控制字符。
      </p>
      <div class="actions">
        <button
          v-if="prefs.commands[index]"
          type="button"
          class="remove"
          @click="clear"
        >
          {{ clearing ? "确认清除？" : "清除命令" }}</button><button
          type="button"
          class="cancel"
          @click="close"
        >
          取消</button
        ><button class="primary" :disabled="!validCommand(draft)">保存</button>
      </div>
    </form>
    <p role="alert" v-if="storageError">{{ storageError }}</p>
  </dialog>
</template>
<style scoped>
dialog {
  max-height: 90vh;
  width: min(470px, 92vw);
}
h2 {
  margin-bottom: 16px;
}
label {
  display: block;
  margin: 10px 0;
  font-size: 13px;
}
input[type="text"],
textarea,
input[type="number"],
pre {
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
textarea,
pre {
  resize: vertical;
  min-height: 126px;
  max-height: 32vh;
  overflow: auto;
  white-space: pre-wrap;
  font:
    14px/1.6 var(--command-font, Consolas),
    monospace;
  user-select: text;
}
pre {
  min-height: 0;
  resize: none;
  padding: 10px 12px;
  background: var(--side);
  border-color: var(--line);
}
textarea {
  height: min(148px, 23vh);
  margin-bottom: 4px;
}
input[type="number"] {
  margin: 0 0 0 auto;
  width: 90px;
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
  padding: 3px 8px;
  color: var(--muted);
}
label kbd {
  float: right;
}
p,
.quiet,
small,
.slots i {
  font-size: 12px;
  color: var(--muted);
}
p {
  margin: 6px 0 12px;
}
.option,
.extra {
  margin: 2px 0;
  display: flex;
  align-items: center;
  height: 32px;
  gap: 4px;
}
.extra {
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
  width: 100%;
  height: 38px;
  justify-content: start;
  padding: 0 8px;
}
.slots span,
small {
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 42%;
}
small {
  margin-left: auto;
}
.slots kbd {
  flex: none;
}
.slots i {
  margin-left: auto;
}
small + i {
  margin-left: 0;
}
.slots button:hover i {
  color: var(--accent);
}
.targets {
  font-size: 13px;
  max-height: 25vh;
  overflow: auto;
}
.targets div {
  margin: 4px 0;
  color: var(--muted);
}
@media (max-height: 600px) {
  dialog {
    padding: 16px 21px;
  }
  h2 {
    margin-bottom: 9px;
  }
  textarea {
    min-height: 70px;
    height: 78px;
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
