<script setup lang="ts">
import { ref, computed, onUnmounted, watch } from "vue";
import AgentSheet from "./AgentSheet.vue";
import Icon from "./Icon.vue";
import {
  type Resource,
  type Library,
  type Note,
  devices,
  scriptFor,
  type PythonDraft,
} from "./agentPreview";
import { invoke } from "@tauri-apps/api/core";
import { lookupLibrary } from "./agentDocuments";
import AgentExtensions from "./AgentExtensions.vue";
import type { Extras, Skill } from "./agentServices";
export type ToolState = Extras & {
  libraries: Library[];
  notes: Note[];
  interpreter: string;
};
const props = defineProps<{
  state: ToolState;
  devicesInScope: string[];
  editor: PythonDraft;
  tab: number;
  canAttach: boolean;
}>();
const emit = defineEmits<{
  close: [];
  attach: [file: Resource];
  skill: [item: Skill];
  python: [script: string];
}>();
const tabs = ["知识库", "长期记忆", "Python 工具", "Skills", "MCP"];
const hits = ref<{ file: string; line?: number; match?: string }[]>([]);
async function folder() {
  try {
    const path = await invoke<string | null>("pick_source", { kind: "folder" });
    if (!path) return;
    const libs = props.state.libraries;
    if (libs.some((l) => l.path === path)) throw Error("目录已添加");
    const id = (libs.at(-1)?.id ?? 0) + 1;
    libs.push({
      id,
      path,
      name: path.split(/[\\/]/).at(-1) || path,
      local: true,
      enabled: true,
      files: [],
    });
    selected.value = id;
    search.value = "";
    await lookup();
  } catch (e) {
    hint.value = String(e);
  }
}
async function lookup(file?: string, line = 1) {
  const lib = library.value;
  if (!lib?.path) return;
  try {
    const result = await lookupLibrary(
      lib.path,
      search.value,
      file,
      Math.max(0, line - 1),
    );
    if (library.value !== lib) return;
    if (file) {
      emit("attach", {
        name: lib.name + " / " + file + " · " + line,
        text: result.text + (result.more ? "\n…分段引用" : ""),
        localOnly: lib.local,
      });
      return;
    }
    hits.value = result.hits;
    hint.value = result.partial ? "部分匹配，缩小范围以继续" : "";
  } catch (e) {
    hint.value = String(e);
  }
}
async function interpreter() {
  try {
    const info = await invoke<{ path: string; version: string }>(
      "python_info",
      { path: props.state.interpreter.trim() },
    );
    props.state.interpreter = info.path;
    hint.value = info.version;
  } catch (e) {
    hint.value = String(e);
  }
}
async function saveScript() {
  try {
    hint.value =
      (await invoke<string>("export_file", {
        name: "script.py",
        text: props.editor.script,
      })) || "";
  } catch (e) {
    hint.value = String(e);
  }
}
function example() {
  props.editor.script = scriptFor(props.editor.targets).replace(
    /for name in \[.*\]/,
    "for name in task.sessions",
  );
}
const page = ref(props.tab),
  selected = ref<number>(),
  search = ref(""),
  hint = ref(""),
  draft = ref(""),
  noteDevice = ref(""),
  editing = ref(-1),
  ticks = ref(0),
  running = ref(false),
  source = ref<HTMLInputElement>();
const library = computed(() =>
  props.state.libraries.find((l) => l.id === selected.value),
);
function saveNote() {
  if (!draft.value.trim()) return;
  const notes = props.state.notes;
  const entry = {
    text: draft.value.trim(),
    device: noteDevice.value,
    source: "手动录入",
    updated: new Date().toLocaleString(),
  };
  if (editing.value < 0) notes.push({ ...entry, enabled: true });
  else Object.assign(notes[editing.value], entry);
  resetNote();
}
function resetNote() {
  noteDevice.value = "";
  editing.value = -1;
  draft.value = "";
}
let timer = 0;
function stop() {
  clearInterval(timer);
  if (running.value) hint.value = "模拟运行已停止";
  running.value = false;
}
function run() {
  if (!props.editor.script.trim()) return;
  ticks.value = 0;
  running.value = true;
  hint.value = "正在回放示例采集数据";
  timer = window.setInterval(() => {
    ticks.value += 5;
    if (ticks.value >= 100) {
      stop();
      hint.value = "演示完成 · 每台 100 份样本 · 峰值 38%";
    }
  }, 180);
}
onUnmounted(stop);
watch(page, () => {
  stop();
  hint.value = "";
});
async function load(e: Event) {
  const el = e.target as HTMLInputElement,
    f = el.files?.[0];
  el.value = "";
  if (!f) return;
  if (f.size > 256 * 1024) {
    hint.value = "脚本超过 256 KB，请选择小一些的文件。";
    return;
  }
  try {
    props.editor.script = await f.text();
    hint.value = "已打开 " + f.name;
  } catch {
    hint.value = "无法读取脚本，请重新选择。";
  }
}
</script>
<template>
  <AgentSheet
    title="Agent 工具"
    icon="Settings"
    class="tool-sheet"
    :class="{ 'python-sheet': page === 2 }"
    @close="emit('close')"
  >
    <template #head
      ><div class="tool-tabs">
        <button
          v-for="(tab, i) of tabs"
          :key="tab"
          :aria-pressed="page === i"
          @click="page = i"
        >
          {{ tab }}
        </button>
      </div></template
    >
    <template v-if="page === 0">
      <div class="sheet-line">
        <strong>本地目录</strong
        ><button class="quiet" @click="folder">
          <Icon name="FolderPlus" />添加目录
        </button>
      </div>

      <p v-if="!state.libraries.length" class="sheet-note">
        选择手册、白盒代码或运维文档所在的文件夹。可分别管理多个目录，按文件名和
        UTF-8 正文检索并引用。
      </p>
      <div
        v-for="(lib, i) of state.libraries"
        :key="lib.id"
        class="folder-entry"
      >
        <div class="sheet-line">
          <label class="agent-check"
            ><input
              type="checkbox"
              v-model="lib.enabled"
              :aria-label="'启用 ' + lib.name"
          /></label>
          <button
            class="folder-label"
            @click="
              selected = selected === lib.id ? undefined : lib.id;
              search = '';
              hits = [];
              lookup();
            "
          >
            <Icon name="Folder" /><span>{{ lib.name }}</span>
            <small>#{{ lib.id }}</small
            ><Icon :name="selected === lib.id ? 'ChevronUp' : 'ChevronDown'" />
          </button>
          <label class="agent-check"
            ><input type="checkbox" v-model="lib.local" />仅本地模型</label
          >
          <button
            :aria-label="'移除目录 ' + lib.name"
            @click="state.libraries.splice(i, 1)"
          >
            <Icon name="Trash2" />
          </button>
        </div>
        <div v-if="selected === lib.id" class="file-list">
          <small>{{ lib.path }}</small>
          <form class="sheet-line" @submit.prevent="lookup()">
            <input
              class="tool-field"
              v-model="search"
              placeholder="文件名或正文"
            /><button class="quiet">搜索</button>
          </form>
          <button
            v-for="h of hits"
            :key="h.file"
            :title="h.match"
            :disabled="!canAttach || !lib.enabled"
            @click="lookup(h.file, h.line)"
          >
            <span>{{ h.file }}{{ h.line ? " · " + h.line : "" }}</span
            ><small>引用</small>
          </button>
        </div>
      </div>
    </template>
    <template v-else-if="page === 1">
      <strong>操作习惯与设备信息</strong>
      <p class="sheet-note">记录需要重复使用的事实。请勿保存密码或密钥。</p>
      <form @submit.prevent="saveNote">
        <label class="sheet-line"
          >使用范围<select v-model="noteDevice" class="tool-field">
            <option value="">全局</option>
            <option
              v-for="name of new Set(
                [...devicesInScope, noteDevice].filter(Boolean),
              )"
              :key="name"
              :value="name"
            >
              {{ name }}
            </option>
          </select></label
        >
        <textarea
          v-model="draft"
          rows="3"
          maxlength="1000"
          aria-label="记忆内容"
          placeholder="例如，修改配置后先验证，等待我确认再保存。"
        />
        <div class="sheet-line">
          <small>{{ draft.length }} / 1000</small
          ><button v-if="editing !== -1" type="button" @click="resetNote">
            取消编辑</button
          ><button class="secondary" :disabled="!draft.trim()">
            {{ editing < 0 ? "添加记忆" : "保存修改" }}
          </button>
        </div>
      </form>
      <div class="sheet-line note-row" v-for="(n, i) in state.notes" :key="i">
        <label class="agent-check"
          ><input type="checkbox" v-model="n.enabled" /><span
            >{{ n.text }}<br /><small
              >{{ n.device || "全局" }} · {{ n.source || "手动录入" }}
              {{ n.updated }}</small
            ></span
          ></label
        >
        <button
          aria-label="编辑记忆"
          @click="
            editing = i;
            noteDevice = n.device || '';
            draft = n.text;
          "
        >
          <Icon name="Pencil" />
        </button>
        <button
          aria-label="删除记忆"
          @click="
            resetNote();
            state.notes.splice(i, 1);
          "
        >
          <Icon name="Trash2" />
        </button>
      </div>
    </template>
    <template v-else-if="page === 2">
      <label class="python-path"
        >本机解释器<input
          v-model="state.interpreter"
          placeholder="指定 python.exe 或虚拟环境路径"
          :disabled="running"
        /><button class="quiet" @click="interpreter">检测</button></label
      >
      <div class="sheet-line">
        <strong>脚本编辑器</strong>
        <input
          hidden
          ref="source"
          type="file"
          accept=".py,.txt"
          @change="load"
        />
        <button @click="source?.click()" :disabled="running" class="quiet">
          打开
        </button>
        <button
          @click="editor.script = editor.saved || scriptFor(editor.targets)"
          :disabled="running"
          class="quiet"
        >
          {{ editor.saved ? "还原" : "加载示例" }}
        </button>
        <button
          class="quiet"
          :disabled="!editor.script.trim() || running"
          @click="
            editor.saved = editor.script;
            hint = '已保存草稿';
          "
        >
          保存草稿
        </button>
      </div>
      <textarea
        v-model="editor.script"
        :readonly="running"
        spellcheck="false"
        rows="11"
        aria-label="Python 脚本"
      />
      <div class="sheet-line runner">
        <small
          >{{ editor.targets.map((d) => devices[d].name).join("、") }} · 每台
          100 次 · 间隔 5 秒 · 加速演示</small
        >
        <button v-if="running" class="secondary" @click="stop">停止回放</button
        ><button
          v-else
          class="secondary"
          :disabled="!editor.script.trim()"
          @click="run"
        >
          模拟运行
        </button>
      </div>
      <div class="sheet-line">
        <button class="quiet" @click="saveScript">另存为 .py</button>
        <button class="quiet" @click="example">按所选会话生成示例</button>
        <button
          class="primary"
          :disabled="running || !editor.script.trim()"
          @click="emit('python', editor.script)"
        >
          本机运行…
        </button>
      </div>
      <p role="status" class="sheet-note">
        <template v-if="running"
          ><progress max="100" :value="ticks" /> {{ ticks }} / 100 · CPU
          {{ 12 + ((ticks * 3) % 27) }}%</template
        >
        <template v-else>{{
          hint || "仅回放示例数据，不调用解释器或执行脚本。"
        }}</template>
      </p>
    </template>
    <AgentExtensions
      v-else
      :key="page"
      :skills="page === 3"
      :state="state"
      :can-attach="canAttach"
      @skill="emit('skill', $event)"
      @attach="emit('attach', $event)"
    />
    <small v-if="page === 0">{{ hint }}</small>
    <template #actions
      ><small>本机加密保存 · 任务启动前确认资料范围</small
      ><button @click="emit('close')">完成</button></template
    >
  </AgentSheet>
</template>
