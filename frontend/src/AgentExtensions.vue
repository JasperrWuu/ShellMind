<script setup lang="ts">
import { computed, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  Mcp,
  keyOf,
  readSkill,
  uid,
  type Server,
  type Capability,
  type Extras,
  type Skill,
} from "./agentServices";
import type { Resource } from "./agentPreview";
const props = defineProps<{
  state: Extras;
  skills: boolean;
  canAttach: boolean;
}>();
const emit = defineEmits<{ attach: [item: Resource]; skill: [item: Skill] }>();
const hint = ref(""),
  busy = ref(false),
  preview = ref<Skill>(),
  selected = ref(""),
  editing = ref(false),
  args = ref("[]"),
  env = ref("{}");
const draft = ref(blank());
function blank(): Server {
  return {
    id: uid(),
    kind: "http",
    address: "",
    token: "",
    args: [],
    env: {},
    name: "",
    cwd: "",
    enabled: false,
    items: [],
    allowed: [],
    readOnly: [],
  };
}
const active = computed(() =>
  props.state.servers.find((s) => s.id === selected.value),
);
const candidate = ref<Capability>(),
  input = ref("{}"),
  action = ref<"test" | "attach">();
async function attempt(work: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  hint.value = "";
  try {
    await work();
  } catch (e) {
    hint.value = String(e);
  } finally {
    busy.value = false;
  }
}
function loadSkill(path?: string) {
  void attempt(async () => {
    const file =
      path || (await invoke<string | null>("pick_source", { kind: "skill" }));
    if (file) preview.value = await readSkill(file);
  });
}
function keep() {
  const skill = preview.value!;
  if (
    props.state.skills.some(
      (s) => s.name === skill.name && s.path !== skill.path,
    )
  ) {
    hint.value = "已有同名 Skill，请修改名称或移除原登记。";
    return;
  }
  const i = props.state.skills.findIndex((s) => s.path === skill.path);
  if (i < 0) props.state.skills.push(skill);
  else props.state.skills.splice(i, 1, skill);
  preview.value = undefined;
  hint.value = "";
}
function edit(s?: Server) {
  draft.value = s ? JSON.parse(JSON.stringify(s)) : blank();
  args.value = JSON.stringify(draft.value.args);
  env.value = JSON.stringify(draft.value.env);
  editing.value = true;
  hint.value = "";
  action.value = undefined;
}
function store() {
  const d = draft.value;
  try {
    if (
      !d.name.trim() ||
      !d.address.trim() ||
      props.state.servers.some((s) => s.id !== d.id && s.name === d.name)
    )
      throw Error("请填写唯一名称和服务地址");
    if (d.kind === "http") {
      if (!/^https?:\/\//i.test(d.address))
        throw Error("请填写 HTTP 或 HTTPS 端点");
      d.env = {};
      d.args = [];
    } else {
      const a = JSON.parse(args.value),
        e = JSON.parse(env.value);
      if (
        !Array.isArray(a) ||
        a.some((x) => typeof x !== "string") ||
        !e ||
        Array.isArray(e) ||
        typeof e !== "object" ||
        Object.values(e).some((x) => typeof x !== "string")
      )
        throw Error("启动参数应为字符串数组，环境变量应为键值对象");
      d.env = e;
      d.args = a;
      d.token = "";
    }
    const i = props.state.servers.findIndex((s) => s.id === d.id);
    Object.assign(d, { enabled: false, items: [], allowed: [], readOnly: [] });
    if (i < 0) props.state.servers.push(d);
    else props.state.servers.splice(i, 1, d);
    selected.value = d.id;
    editing.value = false;
    hint.value = "已保存，测试连接后可选择能力。";
  } catch (e) {
    hint.value = String(e);
  }
}
function review(s: Server, item?: Capability) {
  selected.value = s.id;
  candidate.value = item;
  action.value = item ? "attach" : "test";
  hint.value = "";
  input.value = JSON.stringify(
    Object.fromEntries((item?.arguments ?? []).map((a) => [a.name, ""])),
  );
}
let current: Mcp | undefined;
import { onUnmounted } from "vue";
onUnmounted(() => void current?.close());
function run() {
  void attempt(async () => {
    const s = active.value!,
      item = candidate.value;
    const m = (current = new Mcp(s));
    try {
      if (!item) {
        const items = await m.discover();
        if (JSON.stringify(s.items) !== JSON.stringify(items)) {
          s.allowed = [];
          s.readOnly = [];
        }
        s.items = items;
        s.enabled = true;
        hint.value =
          "连接成功 · " + items.length + " 项能力，勾选后可在任务中使用";
      } else if (s.enabled && s.allowed.includes(keyOf(item))) {
        const result = await m.use(item, JSON.parse(input.value));
        emit("attach", {
          name: s.name + " · " + item.name,
          text: JSON.stringify(result, null, 2),
        });
      }
    } finally {
      await m.close();
      action.value = undefined;
      current = undefined;
    }
  });
}
</script>
<template>
  <template v-if="skills">
    <div class="sheet-line">
      <strong>本机 Skills</strong
      ><button class="secondary" @click="loadSkill()">添加 SKILL.md</button>
    </div>
    <p class="sheet-note">
      导入后在任务输入框键入 / 选择。移除登记会保留原始文件。
    </p>
    <div v-if="preview">
      <strong>{{ preview.name }}</strong>
      <p>{{ preview.description }}</p>
      <small>{{ preview.path }}</small>
      <pre>{{ preview.body }}</pre>
      <div class="sheet-line">
        <button @click="preview = undefined">取消</button
        ><button class="primary" @click="keep">确认登记</button>
      </div>
    </div>
    <div v-for="(s, i) of state.skills" :key="s.path" class="folder-entry">
      <div class="sheet-line">
        <label class="agent-check"
          ><input type="checkbox" v-model="s.enabled" />{{ s.name }}</label
        ><button
          class="quiet"
          :disabled="!canAttach || !s.enabled"
          @click="emit('skill', s)"
        >
          使用</button
        ><button @click="loadSkill(s.path)">查看与刷新</button
        ><button @click="state.skills.splice(i, 1)">移除</button>
      </div>
      <p class="sheet-note">{{ s.description }} · {{ s.path }}</p>
    </div>
  </template>
  <template v-else>
    <div class="sheet-line">
      <strong>MCP 服务</strong
      ><button class="secondary" :disabled="busy" @click="edit()">
        添加服务
      </button>
    </div>
    <form v-if="editing" @submit.prevent="store" class="mcp-editor">
      <input
        class="tool-field"
        v-model="draft.name"
        placeholder="服务名称"
        required
      />
      <select class="tool-field" v-model="draft.kind">
        <option value="http">Streamable HTTP</option>
        <option value="stdio">本地 stdio</option>
      </select>
      <input
        class="tool-field"
        v-model="draft.address"
        @input="draft.token = ''"
        :placeholder="
          draft.kind === 'http' ? '完整 MCP 端点' : '可执行文件完整路径（.exe）'
        "
        required
      />
      <input
        v-if="draft.kind === 'http'"
        class="tool-field"
        v-model="draft.token"
        type="password"
        autocomplete="off"
        placeholder="Bearer 令牌（可选）"
      />
      <template v-else>
        <label
          >启动参数 · JSON 数组<input class="tool-field" v-model="args"
        /></label>
        <input
          class="tool-field"
          v-model="draft.cwd"
          placeholder="工作目录（可选）"
        />
        <label
          >环境变量 · JSON 对象<input
            class="tool-field"
            v-model="env"
            type="password"
        /></label>
      </template>
      <div class="sheet-line">
        <button type="button" @click="editing = false">取消</button
        ><button class="primary">保存配置</button>
      </div>
    </form>
    <template v-else-if="action && active">
      <p>{{ active.name }} · {{ active.address }}</p>
      <p v-if="active.kind === 'stdio'">
        将按本机用户权限启动进程。请核对程序、工作目录和参数。{{ active.cwd }}
        {{ active.args }}
      </p>
      <p v-if="/^http:/i.test(active.address)">
        连接未加密，数据和凭据可能被读取或篡改。
      </p>
      <p v-if="candidate">{{ candidate.name }} · {{ candidate.uri }}</p>
      <textarea
        v-if="candidate?.kind === 'prompts'"
        v-model="input"
        rows="4"
        aria-label="模板参数 JSON"
      />
      <div class="sheet-line">
        <button
          @click="
            current?.close();
            action = undefined;
          "
        >
          取消</button
        ><button class="primary" :disabled="busy" @click="run">
          {{
            busy ? "正在连接…" : candidate ? "读取并添加引用" : "确认测试连接"
          }}
        </button>
      </div>
    </template>
    <template v-else>
      <p class="sheet-note">
        新服务默认关闭。请仅将可信且已核实的查询标为只读。修改服务会暂停使用该服务的任务。
      </p>
      <div class="folder-entry" v-for="(s, i) of state.servers" :key="s.id">
        <div class="sheet-line">
          <label class="agent-check"
            ><input
              type="checkbox"
              v-model="s.enabled"
              :disabled="!s.items.length"
            />{{ s.name }}</label
          ><button class="quiet" @click="review(s)">测试连接</button
          ><button @click="edit(s)">编辑</button
          ><button @click="state.servers.splice(i, 1)">移除</button>
        </div>
        <small>{{ s.address }}</small>
        <template v-if="s.enabled"
          ><div v-for="item of s.items" :key="keyOf(item)" class="sheet-line">
            <label class="agent-check" :title="item.description"
              ><input
                type="checkbox"
                v-model="s.allowed"
                :value="keyOf(item)"
              />{{ keyOf(item) }}</label
            >
            <label v-if="item.kind === 'tools'" class="agent-check"
              ><input
                type="checkbox"
                v-model="s.readOnly"
                :value="keyOf(item)"
              />已核实只读</label
            >
            <button
              v-else
              class="quiet"
              :disabled="!canAttach || !s.allowed.includes(keyOf(item))"
              @click="review(s, item)"
            >
              引用
            </button>
          </div></template
        >
      </div>
    </template>
  </template>
  <p v-if="hint" role="status">{{ hint }}</p>
</template>
<style scoped>
.mcp-editor {
  display: grid;
  gap: 10px;
}
.mcp-editor input {
  width: 100%;
}
</style>
