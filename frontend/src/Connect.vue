<script setup lang="ts">
import { cardKeys, openCard } from "./cardKeys";
import { invoke } from "@tauri-apps/api/core";
import { ref, computed, onMounted } from "vue";
import {
  sameLogin,
  address,
  protocols,
  type Profile,
  type Catalog,
} from "./connections";
import Icon from "./Icon.vue";
import SelectMenu from "./SelectMenu.vue";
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
const p = ref<Profile>({
  ...props.initial,
  config: { ...props.initial.config },
});
const c = computed(() => p.value.config);
const defaultName = computed(() =>
  "host" in c.value && !c.value.host ? "" : address(c.value),
);
const save = ref(!!p.value.id);
const clearSaved = ref(false);
const stored = computed(
  () => !!props.initial.hasSecret && sameLogin(props.initial.config, c.value),
);
const keep = computed(() => stored.value && !clearSaved.value);
const placeholder = computed(() => (keep.value ? "已保存，输入可替换" : ""));
const secret = ref(""),
  error = ref(""),
  busy = ref(false);
const commonPorts = Array.from({ length: 10 }, (_, i) => "COM" + (i + 1));
const detected = ref<string[]>([]);
const ports = computed(() => {
  const names = new Set([...commonPorts, ...detected.value]);
  if (c.value.kind === "Serial" && c.value.device) names.add(c.value.device);
  return [...names]
    .sort((a, b) => Number(a.slice(3)) - Number(b.slice(3)))
    .map((value) => ({
      value,
      label: detected.value.includes(value) ? value + "（已检测到）" : value,
    }));
});
let detecting = false;
async function detectPorts() {
  const config = c.value;
  if (config.kind !== "Serial" || detecting) return;
  detecting = true;
  try {
    const names = await invoke<string[]>("ports");
    detected.value = names
      .map((name) => name.toUpperCase())
      .filter((name) => /^COM[1-9]\d*$/.test(name));
  } catch {
    // Enumeration is best-effort. Opening the chosen port is authoritative.
    detected.value = [];
  } finally {
    if (!config.device) config.device = detected.value[0] ?? commonPorts[0];
    detecting = false;
  }
}
onMounted(() => {
  openCard(modal.value);
  detectPorts();
});
async function choose() {
  try {
    const key = await invoke<string | null>("choose_key");
    if (key && c.value.kind === "SSH" && c.value.key !== null)
      c.value.key = key;
  } catch (e) {
    error.value = String(e);
  }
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
    if (c.value.kind === "Serial" && !c.value.device) throw "请选择串口";
    if (c.value.kind === "SSH" && c.value.key === "") throw "请选择私钥文件";
    const profile = { ...p.value, config: { ...c.value } };
    profile.name = save.value ? profile.name.trim() || defaultName.value : "";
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
  <dialog
    tabindex="-1"
    autofocus
    @keydown="cardKeys"
    ref="modal"
    @cancel.prevent="cancel"
    class="connect"
  >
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
        <SelectMenu
          label="终端程序"
          v-model="c.shell"
          :options="[
            {
              value: 'PowerShell',
              label: 'PowerShell',
              icon: 'SquareTerminal',
            },
            { value: 'cmd', label: '命令提示符 (cmd)', icon: 'SquareTerminal' },
          ]"
        />
        <label
          >起始目录<input v-model.trim="c.cwd" placeholder="用户主目录"
        /></label>
      </template>
      <template v-else-if="c.kind === 'Serial'">
        <div class="fields">
          <SelectMenu
            label="串口"
            v-model="c.device"
            :options="ports"
            @open="detectPorts"
          />
          <label
            >波特率<input
              type="number"
              v-model.number="c.baud"
              min="1"
              max="4294967295"
              required
          /></label>
          <SelectMenu label="数据位" v-model="c.bits" :options="[5, 6, 7, 8]" />
          <SelectMenu label="停止位" v-model="c.stops" :options="[1, 2]" />
          <SelectMenu
            label="校验位"
            v-model="c.parity"
            :options="[
              { value: 'None', label: '无' },
              { value: 'Odd', label: '奇' },
              { value: 'Even', label: '偶' },
            ]"
          />
          <SelectMenu
            label="流控制"
            v-model="c.flow"
            :options="[
              { value: 'None', label: '无' },
              { value: 'Software', label: '软件' },
              { value: 'Hardware', label: '硬件' },
            ]"
          />
        </div>
      </template>
      <template v-else>
        <div class="fields network">
          <label
            >主机名或 IP<input
              v-model.trim="c.host"
              required
              data-host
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
            <SelectMenu
              label="身份验证"
              :options="[
                { value: 'password', label: '密码', icon: 'KeyRound' },
                { value: 'key', label: '私钥', icon: 'FileKey' },
              ]"
              :model-value="c.key === null ? 'password' : 'key'"
              @update:model-value="
                c.key = $event === 'key' ? '' : null;
                secret = '';
              "
            />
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
            ><SelectMenu
              label="分辨率"
              v-model="c.resolution"
              :options="[
                { value: 'auto', label: '跟随窗口' },
                '1280x720',
                '1600x900',
                '1920x1080',
                '2560x1440',
              ]"
              :disabled="c.fullscreen"
            />
          </div>
          <div class="fields">
            <label class="check"
              ><input type="checkbox" v-model="c.fullscreen" />全屏</label
            >
            <label
              class="check"
              title="仅在已点击激活的桌面同步新复制的纯文本，最多 1 MiB"
              ><input
                type="checkbox"
                v-model="c.clipboard"
              />同步文本剪贴板</label
            >
          </div>
          <SelectMenu
            label="系统快捷键"
            v-model="c.systemKeys"
            :options="[
              { value: 'remote', label: '发送到远程桌面' },
              { value: 'local', label: '保留在本机' },
              { value: 'fullscreen', label: '仅全屏时发送到远程桌面' },
            ]"
          />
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
          >会话名称<input
            v-model="p.name"
            :placeholder="defaultName || '留空使用地址和端口'"
            maxlength="100" /></label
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
        ><button class="primary" :disabled="busy">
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
  margin: 17px 0;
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
  font-size: 14px;
  font-weight: 400;
  gap: 8px;
  align-items: center;
}
.check input {
  width: 16px;
  height: 16px;
  margin: 0;
  appearance: none;
  border-radius: 3px;
  padding: 0;
}
.save {
  border-top: 1px solid var(--line);
  padding-top: 16px;
  margin-block: 23px 21px;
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
  margin-block: 17px;
  font:
    500 13px/18px "Segoe UI Variable",
    "Microsoft YaHei UI",
    sans-serif;
}
label input {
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
label > i + input {
  padding-left: 34px;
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
.actions {
  margin-top: 31px;
  padding-top: 21px;
  position: sticky;
  bottom: -23px;
  background: var(--white);
  padding-bottom: 23px;
  margin-bottom: -23px;
}
.actions .primary {
  min-width: 82px;
}
.connect {
  scroll-padding-block: 16px 86px;
}
@media (max-height: 590px) {
  .fields {
    row-gap: 10px;
  }
  .connect {
    padding-block: 17px;
  }
  .fields,
  label {
    margin-block: 10px;
  }
  h2 {
    margin-bottom: 15px;
  }
  .save {
    margin-block: 14px;
    padding-top: 12px;
  }
  .actions {
    bottom: -17px;
    margin-block: 16px -17px;
    padding-block: 14px 17px;
  }
}
</style>
