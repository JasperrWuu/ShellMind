<script setup lang="ts">
import { invoke } from "@tauri-apps/api/core";
import { ref, computed, onMounted } from "vue";
import {
  sameLogin,
  protocols,
  type Profile,
  type Catalog,
} from "./connections";
import Icon from "./Icon.vue";
import FolderPicker from "./FolderPicker.vue";
const props = defineProps<{
  initial: Profile;
  catalog: Catalog;
  edit: boolean;
  submit: (p: Profile, secret: string | null, save: boolean) => Promise<void>;
  createFolder: (parent: number, name: string) => Promise<number>;
}>();
const emit = defineEmits<{ cancel: [] }>();
const modal = ref<HTMLDialogElement>();
const p = ref<Profile>(
  structuredClone(JSON.parse(JSON.stringify(props.initial))),
);
const c = computed(() => p.value.config);
const save = ref(!!p.value.id);
const clearSaved = ref(false);
const stored = computed(
  () => !!props.initial.hasSecret && sameLogin(props.initial.config, c.value),
);
const keep = computed(() => stored.value && !clearSaved.value);
const placeholder = computed(() => (keep.value ? "已保存，输入可替换" : ""));
const secret = ref(""),
  error = ref(""),
  busy = ref(false),
  ports = ref<string[]>([]);
async function refresh() {
  if (c.value.kind !== "Serial") return;
  try {
    ports.value = await invoke<string[]>("ports");
    if (!c.value.device && !p.value.id) c.value.device = ports.value[0] || "";
    error.value =
      c.value.device && !ports.value.includes(c.value.device)
        ? c.value.device + " 不可用，请刷新或重新选择"
        : "";
  } catch (e) {
    error.value = String(e);
  }
}
onMounted(() => {
  modal.value?.showModal();
  refresh();
});
async function choose() {
  const key = await invoke<string | null>("choose_key");
  if (key && c.value.kind === "SSH") c.value.key = key;
}
function cancel() {
  if (!busy.value) {
    secret.value = "";
    emit("cancel");
  }
}
async function submit() {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    if (c.value.kind === "SSH" && c.value.key === "") throw "请选择私钥文件";
    if (save.value && !p.value.name.trim()) throw "请输入会话名称";
    const profile = JSON.parse(JSON.stringify(p.value)) as Profile;
    if (!save.value) profile.name = "";
    const value = secret.value || (clearSaved.value ? "" : null);
    await props.submit(profile, value, save.value);
    secret.value = "";
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <dialog ref="modal" @cancel.prevent="cancel" class="connect">
    <form @submit.prevent="submit">
      <h2>
        <Icon :name="protocols.find((x) => x[1] === c.kind)![0]" />{{
          edit
            ? "编辑会话"
            : c.kind === "Terminal"
              ? "打开本地终端"
              : "新建 " + c.kind + " 连接"
        }}<button type="button" title="关闭" :disabled="busy" @click="cancel">
          <Icon name="X" />
        </button>
      </h2>
      <template v-if="c.kind === 'Terminal'">
        <label
          >终端程序<select v-model="c.shell">
            <option>PowerShell</option>
            <option value="cmd">命令提示符 (cmd)</option>
          </select></label
        >
        <label
          >起始目录<input v-model.trim="c.cwd" placeholder="用户主目录"
        /></label>
      </template>
      <template v-else-if="c.kind === 'Serial'">
        <div class="fields">
          <label
            >串口<select v-model="c.device" required>
              <option v-if="!ports.length" value="">未检测到串口</option>
              <option v-for="dev in ports" :key="dev">{{ dev }}</option>
            </select></label
          ><button type="button" class="outline" @click="refresh">
            <Icon name="RefreshCw" />刷新
          </button>
          <label
            >波特率<input
              type="number"
              v-model.number="c.baud"
              min="1"
              max="4294967295"
              required
          /></label>
          <label
            >数据位<select v-model="c.bits">
              <option v-for="n in [5, 6, 7, 8]" :value="n">{{ n }}</option>
            </select></label
          >
          <label
            >停止位<select v-model="c.stops">
              <option :value="1">1</option>
              <option :value="2">2</option>
            </select></label
          >
          <label
            >校验位<select v-model="c.parity">
              <option value="None">无</option>
              <option value="Odd">奇</option>
              <option value="Even">偶</option>
            </select></label
          >
          <label
            >流控制<select v-model="c.flow">
              <option value="None">无</option>
              <option value="Software">软件</option>
              <option value="Hardware">硬件</option>
            </select></label
          >
        </div>
      </template>
      <template v-else>
        <div class="fields network">
          <label
            >主机名或 IP<input
              v-model.trim="c.host"
              required
              autofocus
              spellcheck="false" /></label
          ><label
            >端口<input
              v-model.number="c.port"
              required
              type="number"
              min="1"
              max="65535"
          /></label>
        </div>
        <template v-if="c.kind === 'Telnet'">
          <div class="fields">
            <label
              >用户名（可选）<Icon name="UserRound" /><input
                v-model.trim="c.user"
                autocomplete="off"
                spellcheck="false"
            /></label>
            <label
              >密码（可选）<input
                v-model="secret"
                :placeholder="placeholder"
                data-secret
                type="text"
                autocomplete="off"
                spellcheck="false"
            /></label>
          </div>
          <p class="warn">
            <Icon name="TriangleAlert" />
            Telnet 明文传输。识别到登录提示时发送一次，留空可手动登录。
          </p></template
        >
        <template v-else-if="c.kind === 'SSH'">
          <div class="fields">
            <label
              >用户名<Icon name="UserRound" /><input
                v-model.trim="c.user"
                required
                autocomplete="off"
            /></label>
            <label
              >身份验证<Icon
                :name="c.key === null ? 'KeyRound' : 'FileKey'"
              /><select
                :value="c.key === null ? 'password' : 'key'"
                @change="
                  c.key =
                    ($event.target as HTMLSelectElement).value === 'key'
                      ? ''
                      : null;
                  secret = '';
                "
              >
                <option value="password">密码</option>
                <option value="key">私钥</option>
              </select></label
            >
          </div>
          <label v-if="c.key !== null"
            >私钥文件<button class="outline file" type="button" @click="choose">
              <Icon name="FolderOpen" />{{ c.key || "选择本地文件" }}
            </button></label
          >
          <label
            >{{ c.key === null ? "密码" : "私钥口令（可选）"
            }}<input
              v-model="secret"
              :placeholder="placeholder"
              type="text"
              data-secret
              spellcheck="false"
              autocomplete="off"
              :required="!edit && c.key === null && !keep"
          /></label>
        </template>
        <template v-else>
          <div class="fields">
            <label
              >用户名<Icon name="UserRound" /><input
                v-model.trim="c.user"
                required /></label
            ><label
              >分辨率<select v-model="c.resolution" :disabled="c.fullscreen">
                <option value="auto">跟随窗口</option>
                <option
                  v-for="x in [
                    '1280x720',
                    '1600x900',
                    '1920x1080',
                    '2560x1440',
                  ]"
                >
                  {{ x }}
                </option>
              </select></label
            >
          </div>
          <label class="check"
            ><input type="checkbox" v-model="c.fullscreen" />全屏</label
          >
          <label
            >密码<input
              v-model="secret"
              :placeholder="placeholder"
              type="text"
              data-secret
              autocomplete="off"
              spellcheck="false"
          /></label>
        </template>
        <label v-if="stored && !secret" class="check">
          <input type="checkbox" v-model="clearSaved" />清除已保存的{{
            c.kind === "SSH" && c.key !== null ? "口令" : "密码"
          }}
        </label>
        <p v-else-if="initial.hasSecret && !stored && !secret" class="changed">
          登录信息已变更，保存时将清除旧凭据。
        </p>
      </template>
      <label class="check save" v-if="!p.id"
        ><input type="checkbox" v-model="save" />保存为会话</label
      >
      <div class="fields" v-if="save">
        <label
          >会话名称<input v-model="p.name" required maxlength="100" /></label
        ><FolderPicker
          v-model="p.folder"
          :catalog="catalog"
          :create-folder="createFolder"
        />
      </div>
      <p role="alert" v-if="error">{{ error }}</p>
      <div class="actions">
        <small v-if="['SSH', 'Telnet', 'RDP'].includes(c.kind)">{{
          save
            ? secret
              ? "凭据将由 Windows 加密保存"
              : keep
                ? "将使用已保存的凭据"
                : "未填写新凭据"
            : "仅本次连接使用"
        }}</small><button
          class="cancel"
          type="button"
          :disabled="busy"
          @click="cancel"
        >
          取消</button
        ><button
          class="primary"
          :disabled="
            busy || (c.kind === 'Serial' && !edit && !ports.includes(c.device))
          "
        >
          {{ edit ? "保存" : c.kind === "Terminal" ? "打开" : "连接" }}
        </button>
      </div>
    </form>
  </dialog>
</template>
<style scoped>
.fields {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  align-items: end;
  margin: 18px 0;
}
.fields label {
  min-width: 0;
  margin: 0;
}
.network {
  grid-template-columns: 1fr 96px;
}
.check {
  display: flex;
  gap: 9px;
  align-items: center;
}
.check input {
  width: 16px;
  height: 16px;
  margin: 0;
  accent-color: var(--accent);
}
.save {
  border-top: 1px solid var(--line);
  padding-top: 16px;
}
.outline {
  border: 1px solid var(--border);
  border-radius: 6px;
  height: 34px;
}
.file {
  margin-top: 7px;
  max-width: 100%;
  padding: 0 10px;
  overflow: hidden;
  white-space: nowrap;
}
small,
.changed {
  margin-right: auto;
  color: var(--muted);
  font-size: 13px;
}
.warn {
  color: var(--warn);
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px;
  background: var(--warnBg);
  border-radius: 6px;
  font-size: 13px;
}
.primary:disabled {
  background: var(--disabled);
}

label {
  position: relative;
  font:
    500 13px/18px "Segoe UI Variable",
    "Microsoft YaHei UI",
    sans-serif;
}
label input,
label select {
  font-size: 14px;
  font-weight: 400;
  margin-top: 7px;
}
label > i {
  position: absolute;
  bottom: 9px;
  left: 11px;
  color: var(--muted);
  pointer-events: none;
}
label > i,
label > i :deep(svg) {
  width: 16px;
  height: 16px;
}
label > i + input,
label > i + select {
  padding-left: 34px;
}
select {
  appearance: none;
  background: url("../../ShellMind-MVP/03-Assets/Icons/ChevronDown.svg") right
    10px center/16px no-repeat;
  padding-right: 30px;
  text-overflow: ellipsis;
}
.check {
  font-size: 14px;
  font-weight: 400;
  gap: 8px;
}
.check input {
  appearance: none;
  border-radius: 3px;
  padding: 0;
}
.check input:checked {
  background: var(--accent);
  border-color: var(--accent);
}
.check input:checked:after {
  content: "";
  display: block;
  width: 14px;
  height: 14px;
  background: var(--white);
  mask: url("../../ShellMind-MVP/03-Assets/Icons/Check.svg") center/14px
    no-repeat;
}
h2 {
  margin-bottom: 27px;
  gap: 11px;
}
.fields,
label {
  margin-block: 17px;
}
.save {
  margin-top: 23px;
  margin-bottom: 21px;
}
.actions {
  margin-top: 31px;
  padding-top: 21px;
}
.actions .primary {
  min-width: 82px;
}
small {
  font-size: 13px;
}
</style>
