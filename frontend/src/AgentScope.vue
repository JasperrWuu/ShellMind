<script setup lang="ts">
import { computed, ref } from "vue";
import { available, insecureReceiver, localReceiver } from "./agent";
import { device, type Host, type LiveJob, type Plan } from "./liveAgent";
import type { ToolState } from "./AgentTools.vue";
import { modes, type Resource } from "./agentPreview";
import type { Session } from "./terminal";
import type { Skill } from "./agentServices";
import AgentSheet from "./AgentSheet.vue";
import { address } from "./connections";
const p = defineProps<{
  state: ToolState;
  title: string;
  mode: number;
  endpoint: string;
  model: string;
  tabs: Session[];
  host?: Host;
  files: Resource[];
  skill?: Skill;
  script?: string;
  resume?: LiveJob;
  scopeOnly: boolean;
  scope?: string[];
}>();
const emit = defineEmits<{
  close: [];
  scope: [keys: string[]];
  run: [plan: Plan];
}>();
const devices = p.tabs.filter(available).map(device);
const targets = ref(
  devices
    .filter((d) =>
      p.resume
        ? p.resume.devices.some(
            (old) =>
              old.name === d.name &&
              old.protocol === d.protocol &&
              old.key === d.key,
          )
        : !p.scope || p.scope.includes(d.key),
    )
    .map((d) => d.key),
);
const profiles =
  p.host
    ?.profiles()
    .filter(
      (pr) => !p.tabs.some((t) => t.profile.id === pr.id && available(t)),
    ) || [];
const saved = ref<number[]>([]),
  folders = ref<number[]>([]),
  services = ref<string[]>([]);
const skillName = ref(p.skill?.name || "");
const memory = ref(false),
  ack = ref(false);
const http = computed(() => !p.script && insecureReceiver(p.endpoint));
const enabled = p.state.libraries.filter(
  (l) => l.enabled && (!l.local || localReceiver(p.endpoint)),
);
const invalid = computed(() => {
  if (p.scopeOnly) return "";
  if (!p.title.trim()) return "缺少任务目标";
  if (
    targets.value.some(
      (key) => !p.tabs.some((t) => available(t) && device(t).key === key),
    )
  )
    return "会话已断开，请重新选择";
  if (!p.script && (!p.model || !p.endpoint)) return "请先配置模型";
  if (
    !p.script &&
    p.files.some((f) => f.localOnly && !localReceiver(p.endpoint))
  )
    return "请移除仅限本机的引用";
  if ((http.value || p.resume) && !ack.value) return "请确认下方提示";
  return "";
});
function start() {
  if (invalid.value) return;
  if (p.scopeOnly) {
    emit("scope", targets.value);
    return;
  }
  emit("run", {
    title: p.title,
    mode: p.mode,
    devices: devices.filter((d) => targets.value.includes(d.key)),
    profiles: profiles.filter((pr) => saved.value.includes(pr.id)),
    folders: folders.value,
    services: p.state.servers.filter(
      (s) => services.value.includes(s.id) && s.enabled,
    ),
    files: p.script ? [] : p.files,
    skill: p.state.skills.find((s) => s.enabled && s.name === skillName.value),
    memory: memory.value,
    script: p.script,
    resume: p.resume,
  });
}
</script>
<template>
  <AgentSheet
    :title="
      scopeOnly
        ? '任务访问范围'
        : script
          ? '本机 Python 任务'
          : resume
            ? '核对恢复范围'
            : '确认真实任务'
    "
    icon="Panes"
    @close="emit('close')"
  >
    <p v-if="!scopeOnly" class="sheet-note">{{ title }}</p>
    <div class="sheet-line">
      <strong>已连接会话</strong
      ><button class="quiet" @click="targets = devices.map((d) => d.key)">
        全选</button
      ><button class="quiet" @click="targets = []">清空</button>
    </div>
    <small v-if="!devices.length">暂无已连接的文本会话。</small>
    <label v-for="d of devices" :key="d.key" class="agent-check target-row"
      ><input type="checkbox" v-model="targets" :value="d.key" />{{ d.name
      }}<small>{{ d.protocol }} · {{ d.key }}</small></label
    >
    <template v-if="!scopeOnly">
      <template v-if="!script">
        <details v-if="profiles.length">
          <summary>
            允许新建连接 · {{ saved.length }} / {{ profiles.length }}
          </summary>
          <label
            class="agent-check target-row"
            v-for="pr of profiles"
            :key="pr.id"
            ><input type="checkbox" v-model="saved" :value="pr.id" />{{ pr.name
            }}<small
              >{{ pr.config.kind }} · {{ address(pr.config) }}</small
            ></label
          >
        </details>
        <div v-if="files.length" class="sheet-note">
          随任务发送 {{ files.map((f) => f.name).join("、") }}
        </div>
        <label class="sheet-line" v-if="state.skills.some((s) => s.enabled)"
          >本次 Skill<select class="tool-field" v-model="skillName">
            <option value="">不使用</option>
            <option
              v-for="s of state.skills.filter((s) => s.enabled)"
              :key="s.path"
              :value="s.name"
            >
              {{ s.name }} · {{ s.description }}
            </option>
          </select></label
        >
        <label
          class="agent-check target-row"
          v-if="state.notes.some((n) => n.enabled)"
          ><input type="checkbox" v-model="memory" />引用已启用的长期记忆</label
        >
        <label class="agent-check target-row" v-for="l of enabled" :key="l.id"
          ><input type="checkbox" v-model="folders" :value="l.id" />知识库 ·
          {{ l.name }}<small>#{{ l.id }}</small></label
        >
        <label
          class="agent-check target-row"
          v-for="s of state.servers.filter(
            (s) => s.enabled && s.allowed.length,
          )"
          :key="s.id"
          ><input type="checkbox" v-model="services" :value="s.id" />MCP ·
          {{ s.name }}<small>{{ s.allowed.join("、") }}</small></label
        >
      </template>
      <div class="scope-summary">
        <div>
          权限<span>{{ modes[mode].name }} · {{ modes[mode].hint }}</span>
        </div>
        <div v-if="!script">
          接收方<span>{{ model }} · {{ endpoint }}</span>
        </div>
        <div v-else>
          解释器<span>{{
            state.interpreter || "本机 PATH 中的 python.exe"
          }}</span>
        </div>
        <p class="sheet-note" v-if="!script">
          授权后，模型可读取所选会话的历史、回显及资料，并在权限范围内操作真实设备。请检查内容是否包含敏感信息。
        </p>
      </div>
      <label class="agent-check" v-if="http || resume"
        ><input type="checkbox" v-model="ack" /><span v-if="http"
          >HTTP 未加密，密钥与资料可能被读取或篡改。 </span
        ><span v-if="resume"
          >将把已完成步骤的摘要发送给上述模型。已核对未确认操作和当前目标。 </span
        >确认继续</label
      >
    </template>
    <template #actions
      ><small role="status">{{
        invalid || "已选 " + targets.length + " 个会话"
      }}</small
      ><button @click="emit('close')">取消</button
      ><button class="primary" :disabled="!!invalid" @click="start">
        {{ scopeOnly ? "完成" : script ? "审阅脚本" : "启动任务" }}
      </button></template
    >
  </AgentSheet>
</template>
