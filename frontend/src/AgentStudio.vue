<script setup lang="ts">
import { computed, ref, watch, nextTick, reactive } from "vue";
import { available, capture, describe, type Quote } from "./agent";
import type { Session } from "./terminal";
import AgentContext from "./AgentContext.vue";
import AgentTools, { type ToolState } from "./AgentTools.vue";
import AgentSheet from "./AgentSheet.vue";
import AgentStage from "./AgentStage.vue";
import AgentTimeline from "./AgentTimeline.vue";
import Icon from "./Icon.vue";
import SelectMenu from "./SelectMenu.vue";
import logo from "../../ShellMind-MVP/03-Assets/ShellMind-Cat.svg";
import {
  usePreview,
  modes,
  examples,
  devices,
  finished,
  labels,
  change,
  report,
  pythonDraft,
  type Resource,
  type Job,
} from "./agentPreview";
import "./studio.css";
import { documentText, structured, saveReport } from "./agentDocuments";

import type { Skill } from "./agentServices";
import { useLive, ended, type Plan, type LiveJob } from "./liveAgent";
import AgentLive from "./AgentLive.vue";
import AgentScope from "./AgentScope.vue";
import AgentHistory from "./AgentHistory.vue";

const props = defineProps<{
  tabs: Session[];
  current?: Session;
  active: boolean;
  stage: boolean;
  model: string;
  endpoint?: string;
}>();
const emit = defineEmits<{ attention: [count: number]; chat: [] }>();
const modal = defineModel<boolean>("modal", { required: true });
const { jobs, job, current, start, waiting, transition } = usePreview();
const listing = ref(false),
  draft = ref(""),
  extra = ref(""),
  mode = ref(1),
  scenario = ref(0),
  targets = ref([0, 1]);
const sheet = ref<
  | "history"
  | "live"
  | "tools"
  | "file"
  | "scope"
  | "start"
  | "context"
  | "review"
  | "remove"
>();
const controls = ref<HTMLElement>(),
  field = ref<HTMLTextAreaElement>(),
  file = ref<HTMLInputElement>(),
  folder = ref<HTMLInputElement>(),
  image = ref<HTMLInputElement>(),
  feed = ref<HTMLElement>();
const menu = ref<"add" | "mode">(),
  preview = ref<Resource>(),
  hiddenStage = ref(false),
  error = ref(""),
  toolTab = ref(0),
  removeId = ref(0);
const files = ref<Resource[]>([]);
const resources = reactive<ToolState>({
  libraries: [],
  skills: [],
  servers: [],
  notes: [],
  interpreter: "",
});
const scratch = reactive(pythonDraft([0]));
const live = useLive(props, resources, scratch);
const real = live.job,
  liveJobs = live.jobs;
const manualDemo = ref(false);
const connected = computed(
  () => !!props.endpoint && !!props.model && !manualDemo.value,
);
const scopeOnly = ref(false),
  access = ref<string[]>(),
  script = ref(""),
  resume = ref<LiveJob>(),
  chosenSkill = ref<Skill>();
const skillIndex = ref(0);
const matches = computed(() =>
  draft.value.startsWith("/") && !draft.value.includes(" ")
    ? resources.skills.filter(
        (s) => s.enabled && s.name.startsWith(draft.value.slice(1)),
      )
    : [],
);
watch(draft, () => (skillIndex.value = 0));
function choose(s: Skill) {
  chosenSkill.value = s;
  sheet.value = undefined;
  draft.value = draft.value.replace(/^\/\S*\s*/, "");
  nextTick(() => field.value?.focus());
}
function skillKeys(e: KeyboardEvent) {
  if (!matches.value.length || e.isComposing) return;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    skillIndex.value =
      (skillIndex.value +
        (e.key === "ArrowDown" ? 1 : -1) +
        matches.value.length) %
      matches.value.length;
  }
  if (e.key === "Escape") {
    draft.value = "";
    e.stopPropagation();
  }
}
function launchLive(only = false, python = "", prior?: LiveJob) {
  scopeOnly.value = only;
  script.value = python;
  resume.value = prior;
  previewTitle.value =
    prior?.title || (python ? "运行 Python 脚本" : draft.value.trim());
  sheet.value = "live";
}
function runLive(plan: Plan) {
  sheet.value = undefined;
  listing.value = false;
  current.value = 0;
  error.value = "";
  if (!plan.resume && !plan.script) {
    files.value = [];
    draft.value = "";
    chosenSkill.value = undefined;
  }
  void live.start(plan);
}
async function exportPreview(ext?: string) {
  try {
    copyState.value =
      (await saveReport(
        ext ? "任务报告." + ext : preview.value?.name || "报告.md",
        fileText.value,
      )) || "";
  } catch (e) {
    copyState.value = String(e);
  }
}
const availableTabs = computed(() => props.tabs.filter(available));
const following = computed(
  () =>
    job.value &&
    !hiddenStage.value &&
    props.stage &&
    props.active &&
    !listing.value,
);
const scope = ref<number[]>([]);
watch(sheet, (v) => {
  if (v === "start" || v === "scope") scope.value = [...targets.value];
});
const assigned = computed(() =>
  targets.value.map((d) => devices[d].name).join("、"),
);
const approved = ref(false);
const previewTitle = ref("");
const copyState = ref("");
async function copyText() {
  try {
    await navigator.clipboard.writeText(fileText.value);
    copyState.value = "已复制";
  } catch {
    copyState.value = "复制失败，请手动选择文字";
  }
}
const noteDrafts = new Map<number, string>();
watch([waiting, live.pending], ([v, n]) => emit("attention", v + n));

watch(
  sheet,
  (v) => {
    modal.value = !!v;
    menu.value = undefined;
    approved.value = false;
  },
  { flush: "sync" },
);
watch(
  () => props.active,
  (a) => {
    if (!a) menu.value = undefined;
  },
);
watch(current, (id, old) => {
  if (old) noteDrafts.set(old, extra.value);
  extra.value = noteDrafts.get(id) ?? "";
  hiddenStage.value = false;
  error.value = "";
});
function bottom(force = false) {
  const el = feed.value;
  if (!force && el && el.scrollHeight - el.scrollTop - el.clientHeight > 60)
    return;
  nextTick(() => {
    if (feed.value) feed.value.scrollTop = feed.value.scrollHeight;
  });
}
watch(
  () => [job.value?.status, job.value?.cursor],
  () => bottom(),
);
watch([current, listing], () => bottom(true));
function create() {
  live.selected.value = "";
  access.value = undefined;
  manualDemo.value = false;
  current.value = 0;
  listing.value = false;
  error.value = "";
  nextTick(() => field.value?.focus());
}
function toggleList() {
  listing.value = !listing.value;
  menu.value = undefined;
}
function tools(tab = 0) {
  toolTab.value = tab;
  sheet.value = "tools";
}
defineExpose({ create, listing, toggleList, tools });
function openMenu(which: "add" | "mode") {
  menu.value = menu.value === which ? undefined : which;
  if (menu.value)
    nextTick(() =>
      controls.value
        ?.querySelector<HTMLButtonElement>(
          which === "mode"
            ? "[role=menuitem].chosen"
            : "[role=menuitem]:enabled",
        )
        ?.focus(),
    );
}
function closeMenu() {
  if (!menu.value) return;
  const old = menu.value;
  menu.value = undefined;
  controls.value
    ?.querySelector<HTMLButtonElement>("[data-trigger=" + old + "]")
    ?.focus();
}
function keys(e: KeyboardEvent) {
  if (e.key === "Escape") {
    if (menu.value) closeMenu();
    else if (listing.value) listing.value = false;
    return;
  }
  if (!menu.value || !["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key))
    return;
  e.preventDefault();
  const list = Array.from(
    controls.value!.querySelectorAll<HTMLButtonElement>(
      "[role=menuitem]:enabled",
    ),
  );
  const i = list.indexOf(document.activeElement as HTMLButtonElement);
  list[
    e.key === "Home"
      ? 0
      : e.key === "End"
        ? list.length - 1
        : (i + (e.key === "ArrowUp" ? -1 : 1) + list.length) % list.length
  ]?.focus();
}
function attach(items: Resource[]) {
  const room = 32 - files.value.length;
  files.value.push(...items.slice(0, room));
  error.value =
    items.length > room ? "最多保留 32 个附件，超出部分未添加。" : "";
  menu.value = undefined;
  sheet.value = undefined;
  nextTick(() => field.value?.focus());
}
function upload(e: Event) {
  const el = e.target as HTMLInputElement;
  attach(
    Array.from(el.files ?? []).map((f) => ({
      name: f.webkitRelativePath || f.name,
      file: f,
    })),
  );
  el.value = "";
}
function quote() {
  const tab = props.current,
    text = tab?.selection();
  if (!tab || !text?.trim()) {
    error.value = "请先在当前终端选中文字。";
    closeMenu();
    return;
  }
  attach([{ name: describe(tab) + " · 选区", text: capture(tab, text).text }]);
}
function quoteMany(quotes: Quote[]) {
  attach(quotes.map((q) => ({ name: q.label, text: q.text })));
}
const fileText = ref(""),
  picture = ref("");
watch(sheet, (v, _, onCleanup) => {
  copyState.value = "";
  if (v !== "file" || !preview.value) return;
  const r = preview.value,
    f = r.file;
  picture.value = "";
  fileText.value = r.text ?? "";
  if (!f) return;
  if (structured(f.name) && f.size <= 16 * 1024 * 1024) {
    let active = true;
    onCleanup(() => (active = false));
    fileText.value = "正在提取文档正文…";
    f.arrayBuffer()
      .then((data) => documentText(f.name, data))
      .then((text) => {
        if (active) fileText.value = text;
      })
      .catch((e) => {
        if (active) fileText.value = String(e);
      });
    return;
  }
  if (f.size > 4 * 1024 * 1024) {
    fileText.value = "文件超过 4 MB，仅展示文件名。";
    return;
  }
  if (/^image\/(png|jpeg|webp)$/.test(f.type)) {
    const reader = new FileReader();
    reader.onload = () => (picture.value = String(reader.result));
    reader.onerror = () => (fileText.value = "图片读取失败，请重新选择文件。");
    reader.readAsDataURL(f);
    onCleanup(() => {
      reader.abort();
      picture.value = "";
    });
  } else if (
    f.type.startsWith("text/") ||
    /\.(json|md|log|py|rs|c|cpp|ts|vue|js|cfg|yaml|ini|conf|csv|txt)$/i.test(
      f.name,
    )
  ) {
    let canceled = false;
    onCleanup(() => (canceled = true));
    fileText.value = "正在读取…";
    f.slice(0, 65536)
      .text()
      .then((t) => {
        if (!canceled)
          fileText.value = t + (f.size > 65536 ? "\n…仅预览前 64 KB" : "");
      })
      .catch(() => {
        if (!canceled) fileText.value = "无法预览文件。";
      });
  } else fileText.value = "此格式仅展示文件名，尚未接入内容解析。";
});
function show(r: Resource) {
  preview.value = r;
  sheet.value = "file";
}
function begin(i?: number) {
  if (i === undefined && connected.value) {
    const match = draft.value.match(/^\/(\S+)\s+([\s\S]+)/);
    if (match) {
      const s = resources.skills.find((s) => s.enabled && s.name === match[1]);
      if (!s) {
        error.value = "Skill 未启用或不存在";
        return;
      }
      choose(s);
    }
    if (
      chosenSkill.value &&
      !resources.skills.some((s) => s === chosenSkill.value && s.enabled)
    ) {
      error.value = "Skill 已变更，请重新选择";
      return;
    }
    if (draft.value.trim()) launchLive();
    return;
  }
  previewTitle.value = i !== undefined ? examples[i].text : draft.value.trim();
  if (!previewTitle.value) return;
  scenario.value =
    i ??
    (/python|cpu|采集/i.test(draft.value)
      ? 2
      : /对比|差异/.test(draft.value)
        ? 1
        : 0);
  sheet.value = "start";
}
function confirm() {
  targets.value = [...scope.value].sort();
  if (sheet.value === "start") {
    start({
      title: previewTitle.value,
      mode: mode.value,
      targets: [...targets.value].sort(),
      files: files.value,
      scenario: scenario.value,
      model: props.model || "本地演示",
    });
    if (draft.value.trim() === previewTitle.value) draft.value = "";
    files.value = [];
    error.value = "";
  }
  sheet.value = undefined;
}
function approve() {
  const j = job.value;
  if (!j || j.status !== "review" || !approved.value) return;
  j.approved = true;
  transition(j, "queued");
  sheet.value = undefined;
}
function reject() {
  const j = job.value;
  if (!j || j.status !== "review") return;
  j.notes.push("已拒绝变更，仅保留排查结果。");
  j.status = "done";
  sheet.value = undefined;
}
function take(j: Job) {
  j.follow = false;
  j.approved = false;
  transition(j, "taken");
}
function resumeDemo(j: Job) {
  if (j.status === "offline") j.notes.push("已模拟重连并重新核对设备身份。");
  if (j.status === "taken")
    j.notes.push("已交还控制权，重新核对提示符和配置。");
  transition(j, "queued");
}
function addNote(j: Job) {
  if (!extra.value.trim() || finished(j) || j.status === "stopping") return;
  j.notes.push(extra.value.trim());
  extra.value = "";
  if (j.status === "running" || j.status === "queued") transition(j, "paused");
  j.approved = false;
  bottom(true);
}
function remove() {
  const j = jobs.value.find((j) => j.id === removeId.value);
  if (j && finished(j)) {
    jobs.value = jobs.value.filter((x) => x.id !== j.id);
    noteDrafts.delete(j.id);
    if (j === job.value || current.value === j.id) current.value = 0;
    if (!jobs.value.length) listing.value = false;
  }
  sheet.value = undefined;
}
function inputKey(e: KeyboardEvent) {
  if (e.isComposing || e.shiftKey) return;
  e.preventDefault();
  if (!e.repeat) {
    if (!job.value && matches.value.length) {
      choose(matches.value[skillIndex.value]);
      return;
    }
    if (job.value) addNote(job.value);
    else begin();
  }
}
</script>
<template>
  <div class="studio" @keydown="keys">
    <Teleport v-if="following && job" to="#agent-sandbox">
      <AgentStage
        :job="job"
        @close="hiddenStage = true"
        @take="take(job)"
        @resume="resumeDemo(job)"
      />
    </Teleport>
    <small v-if="live.warning.value" role="alert">{{
      live.warning.value
    }}</small>
    <div class="studio-list" v-if="listing">
      <div v-if="liveJobs.length" class="sheet-line">
        <strong>真实任务</strong><small>本机 · {{ liveJobs.length }}</small>
      </div>
      <div
        v-for="j of liveJobs"
        :key="j.id"
        class="job-item"
        :class="{ chosen: j.id === live.selected.value }"
      >
        <button
          @click="
            current = 0;
            live.selected.value = j.id;
            listing = false;
          "
        >
          <span>{{ j.title }}</span><small
            >{{ j.state }} · {{ j.created }}</small
          >
        </button>
        <button
          v-if="ended(j) || ['待恢复', '已暂停', '已接管'].includes(j.state)"
          title="移除本地记录"
          @click="live.remove(j)"
        >
          <Icon name="Trash2" />
        </button>
      </div>
      <div class="sheet-line">
        <strong>演示任务</strong><small>当前窗口 · {{ jobs.length }}</small>
      </div>
      <div class="no-jobs" v-if="!jobs.length && !liveJobs.length">
        <Icon name="History" />还没有任务<button
          class="secondary"
          @click="create"
        >
          新任务
        </button>
      </div>
      <div
        v-for="j in jobs"
        :key="j.id"
        class="job-item"
        :class="{ chosen: job === j }"
      >
        <button
          @click="
            live.selected.value = '';
            current = j.id;
            listing = false;
          "
        >
          <span>{{ j.title }}</span><small
            ><em :class="j.status">{{ labels[j.status] }}</em> ·
            {{ modes[j.mode].name }} · {{ j.started }}</small
          >
        </button>
        <button
          v-if="finished(j)"
          title="删除任务"
          aria-label="删除任务"
          @click="
            removeId = j.id;
            sheet = 'remove';
          "
        >
          <Icon name="Trash2" />
        </button>
      </div>
    </div>
    <AgentLive
      v-else-if="real"
      :key="real.id"
      :job="real"
      @show="show"
      @resolve="live.resolve(real, $event)"
      @stop="live.stop(real, $event)"
      @resume="launchLive(false, '', real)"
      @modal="modal = $event"
    />
    <template v-else-if="!job">
      <div class="studio-start">
        <div class="greeting">
          <img :src="logo" width="26" height="26" alt="" /><strong
            >要处理什么任务？</strong
          >
        </div>
        <p>
          {{
            connected
              ? "输入任务后核对范围，或先体验下方演示。"
              : "输入任务，或从下方示例开始。"
          }}
        </p>
        <div class="examples">
          <button v-for="(ex, i) in examples" :key="i" @click="begin(i)">
            <Icon :name="ex.icon" /><span>{{ ex.label }}</span
            ><Icon name="ChevronRight" />
          </button>
        </div>
        <div class="preview-note" v-if="endpoint">
          <Icon name="Info" /><span
            >{{ connected ? "输入框连接真实模型。" : "当前仅演示。"
            }}<button @click="manualDemo = !manualDemo">
              {{ connected ? "切换到演示" : "使用真实模型" }}
            </button></span
          >
        </div>
        <div class="preview-note" v-else>
          <Icon name="Info" /><span
            >当前使用模拟设备。<button @click="emit('chat')">
              切换到模型问答
            </button></span
          >
        </div>
      </div>
      <div class="studio-composer">
        <div v-if="matches.length" class="skill-list">
          <button
            v-for="(s, i) of matches"
            :key="s.path"
            :aria-pressed="i === skillIndex"
            @click="choose(s)"
          >
            /{{ s.name }} · {{ s.description }}
          </button>
        </div>
        <div class="compose-box">
          <button
            v-if="chosenSkill"
            class="quiet"
            @click="chosenSkill = undefined"
          >
            /{{ chosenSkill.name }} <Icon name="X" />
          </button>
          <div class="attachments" v-if="files.length">
            <div v-for="(f, i) of files" :key="i">
              <button :title="f.name" @click="show(f)">
                <Icon name="LogFile" /><span>{{ f.name }}</span></button
              ><button
                :aria-label="'移除 ' + f.name"
                @click="
                  files.splice(i, 1);
                  error = '';
                "
              >
                <Icon name="X" />
              </button>
            </div>
          </div>
          <small role="alert" v-if="error">{{ error }}</small>
          <textarea
            ref="field"
            v-model="draft"
            rows="2"
            maxlength="12000"
            placeholder="描述要完成的任务…"
            aria-label="任务目标"
            @keydown="skillKeys"
            @keydown.enter="inputKey"
          />
          <div
            class="compose-row"
            ref="controls"
            @focusout="
              !($event.relatedTarget as HTMLElement)?.closest(
                '[data-trigger],.dock-menu',
              ) && (menu = undefined)
            "
          >
            <button
              aria-label="添加附件或引用"
              title="添加附件或引用"
              aria-haspopup="menu"
              :aria-expanded="menu === 'add'"
              data-trigger="add"
              @click="openMenu('add')"
            >
              <Icon name="Plus" />
            </button>
            <button
              title="任务访问范围"
              aria-label="任务访问范围"
              @click="connected ? launchLive(true) : (sheet = 'scope')"
            >
              <Icon name="SquareTerminal" />{{
                connected
                  ? access
                    ? access.length + " 个会话"
                    : "全部会话"
                  : targets.length === 2
                    ? "全部会话"
                    : assigned
              }}
            </button>
            <button
              title="操作权限"
              aria-label="操作权限"
              aria-haspopup="menu"
              :aria-expanded="menu === 'mode'"
              data-trigger="mode"
              @click="openMenu('mode')"
            >
              {{ modes[mode].name }}<Icon name="ChevronDown" />
            </button>
            <button
              class="go"
              :aria-label="connected ? '确认任务范围' : '预览任务'"
              title="预览任务 · Enter"
              :disabled="!draft.trim()"
              @click="begin()"
            >
              <Icon name="ArrowUp" />
            </button>
            <div v-if="menu === 'add'" class="dock-menu" role="menu">
              <button
                role="menuitem"
                @click="
                  menu = undefined;
                  file?.click();
                "
              >
                <Icon name="LogFile" />添加文件
              </button>
              <button
                role="menuitem"
                @click="
                  menu = undefined;
                  image?.click();
                "
              >
                <Icon name="Eye" />添加图片
              </button>
              <button
                role="menuitem"
                @click="
                  menu = undefined;
                  folder?.click();
                "
              >
                <Icon name="Folder" />添加文件夹
              </button>
              <hr />
              <button
                role="menuitem"
                :disabled="!props.current || !available(props.current)"
                @click="quote"
              >
                <Icon name="TextCursorInput" />引用终端选区
              </button>
              <button
                role="menuitem"
                :disabled="!availableTabs.length"
                @click="sheet = 'context'"
              >
                <Icon name="History" />引用最近输出
              </button>
              <button
                role="menuitem"
                :disabled="
                  !tabs.some(
                    (t) => t.profile.config.kind !== 'RDP' && t.attempt(),
                  )
                "
                @click="sheet = 'history'"
              >
                <Icon name="History" />浏览完整历史
              </button>
              <button role="menuitem" @click="tools(0)">
                <Icon name="FolderOpen" />引用知识库文件
              </button>
              <button role="menuitem" @click="tools(3)">
                <Icon name="Sparkles" />Skills
              </button>
              <button role="menuitem" @click="tools(4)">
                <Icon name="Panes" />MCP
              </button>
            </div>
            <div v-if="menu === 'mode'" class="dock-menu mode-menu" role="menu">
              <button
                role="menuitem"
                v-for="(m, i) in modes"
                :key="m.name"
                :class="{ chosen: i === mode }"
                @click="
                  mode = i;
                  closeMenu();
                "
              >
                <Icon :name="m.icon" /><span
                  >{{ m.name }}<small>{{ m.hint }}</small></span
                ><Icon v-if="i === mode" name="Check" />
              </button>
            </div>
          </div>
        </div>
      </div>
      <input ref="file" type="file" hidden multiple @change="upload" />
      <input
        ref="folder"
        type="file"
        hidden
        webkitdirectory
        multiple
        @change="upload"
      />
      <input
        ref="image"
        type="file"
        hidden
        multiple
        accept="image/png,image/jpeg,image/webp"
        @change="upload"
      />
    </template>
    <template v-else>
      <div class="task-bar">
        <span>演示任务</span><span>{{ modes[job.mode].name }}</span>
        <button
          v-if="stage"
          class="quiet"
          :aria-pressed="job.follow && !hiddenStage"
          @click="
            job.follow = hiddenStage || !job.follow;
            hiddenStage = false;
            if (job.follow)
              job.selected = job.steps[job.cursor]?.device ?? job.selected;
          "
        >
          <Icon :name="job.follow && !hiddenStage ? 'Check' : 'Eye'" />跟随
          Agent
        </button>
        <button
          v-else
          class="quiet"
          @click="
            show({
              name: '模拟终端回显',
              text:
                job.steps
                  .slice(0, job.cursor)
                  .map(
                    (s) =>
                      devices[s.device].name +
                      ' > ' +
                      s.command +
                      '\n' +
                      s.output,
                  )
                  .join('\n\n') || '等待读取…',
            })
          "
        >
          查看模拟回显
        </button>
      </div>
      <div class="task-feed" ref="feed">
        <AgentTimeline
          :key="job.id"
          :job="job"
          @preview="show"
          @python="tools(2)"
          @review="sheet = 'review'"
          @reject="reject"
          @resume="resumeDemo(job)"
          @offline="
            job.approved = false;
            transition(job, 'offline');
          "
        />
      </div>
      <div class="task-controls">
        <div v-if="finished(job)" class="sheet-line">
          <button
            class="quiet"
            @click="
              draft = job.title;
              mode = job.mode;
              targets = [...job.targets];
              files = [...job.files];
              create();
            "
          >
            复用任务
          </button>
          <button
            v-if="job.status === 'done'"
            class="secondary"
            @click="show({ name: '排查记录.md', text: report(job) })"
          >
            <Icon name="LogFile" />查看报告
          </button>
        </div>
        <div v-else-if="job.status === 'stopping'" class="sheet-line">
          <button class="stop" disabled><Icon name="Square" />停止中</button>
        </div>
        <template v-else>
          <div class="sheet-line">
            <button
              v-if="job.status === 'running'"
              @click="transition(job, 'paused')"
            >
              暂停
            </button>
            <button
              v-if="job.status === 'paused' || job.status === 'taken'"
              @click="resumeDemo(job)"
            >
              {{ job.status === "taken" ? "交还 Agent" : "继续" }}
            </button>
            <button
              v-if="['paused', 'running', 'review'].includes(job.status)"
              @click="take(job)"
            >
              接管
            </button>
            <button class="stop" @click="transition(job, 'stopping')">
              <Icon name="Square" />停止
            </button>
          </div>
          <div class="compose-box inline">
            <textarea
              v-model="extra"
              maxlength="2000"
              rows="1"
              aria-label="补充要求"
              placeholder="补充要求并暂停…"
              @keydown.enter="inputKey"
            /><button
              class="go"
              title="添加补充要求"
              aria-label="添加补充要求"
              :disabled="!extra.trim()"
              @click="addNote(job)"
            >
              <Icon name="ArrowUp" />
            </button>
          </div>
        </template>
      </div>
    </template>
    <AgentHistory
      v-if="sheet === 'history'"
      :tabs="tabs"
      :current="props.current"
      @close="sheet = undefined"
      @attach="attach([$event])"
    />
    <AgentScope
      v-if="sheet === 'live'"
      :scope-only="scopeOnly"
      :title="previewTitle"
      :mode="script ? 1 : (resume?.mode ?? mode)"
      :state="resources"
      :endpoint="endpoint || ''"
      :model="model"
      :tabs="tabs"
      :host="live.host"
      :files="resume ? [] : files"
      :skill="resume ? undefined : chosenSkill"
      :script="script"
      :resume="resume"
      :scope="resume ? resume.devices.map((d) => d.key) : access"
      @close="sheet = undefined"
      @scope="
        access = $event;
        sheet = undefined;
      "
      @run="runLive"
    />
    <AgentTools
      v-if="sheet === 'tools'"
      :devices-in-scope="
        availableTabs.map((t) => t.profile.config.kind + ' · ' + describe(t))
      "
      :state="resources"
      :editor="job?.editor ?? scratch"
      :tab="toolTab"
      :can-attach="!job && !listing && !real"
      @skill="choose"
      @python="launchLive(false, $event)"
      @close="sheet = undefined"
      @attach="attach([$event])"
    />
    <AgentContext
      v-if="sheet === 'context'"
      :tabs="tabs"
      :initial="[]"
      :preferred="props.current?.id ?? availableTabs[0]?.id"
      model="本地预览"
      endpoint="仅作为附件，不发送"
      local-only
      @close="sheet = undefined"
      @add="quoteMany"
    />
    <AgentSheet
      v-if="sheet === 'scope' || sheet === 'start'"
      :title="sheet === 'start' ? '预览任务' : '任务访问范围'"
      icon="Panes"
      @close="sheet = undefined"
    >
      <p class="sheet-note">
        模拟设备与固定回显，仅用于体验交互。不会连接设备、调用模型或上传附件。
      </p>
      <div class="scenario-select" v-if="sheet === 'start'">
        演示流程
        <SelectMenu
          inline
          v-model="scenario"
          label="演示流程"
          :options="
            examples.map((e, value) => ({
              label: e.label,
              icon: e.icon,
              value,
            }))
          "
        />
      </div>
      <div class="sheet-line">
        <strong>模拟会话</strong><small>已选 {{ scope.length }} / 2</small>
      </div>
      <label v-for="(d, i) of devices" :key="i" class="agent-check target-row"
        ><input type="checkbox" v-model="scope" :value="i" />{{ d.name }} ·
        {{ d.role }}<small>SSH · {{ d.addr }}</small></label
      >
      <div class="scope-summary">
        <div>
          权限<span>{{ modes[mode].name }} · {{ modes[mode].hint }}</span>
        </div>
        <div>
          资料<span
            >{{ files.length }} 个附件 ·
            {{ resources.libraries.filter((l) => l.enabled).length }} 个知识库 ·
            {{ resources.notes.filter((n) => n.enabled).length }} 条记忆</span
          >
        </div>
        <div>
          模型<span>{{
            model ? model + " · " + endpoint + "（不调用）" : "本次演示无需配置"
          }}</span>
        </div>
      </div>
      <template #actions
        ><small v-if="!scope.length">请至少选择一台设备</small
        ><button @click="sheet = undefined">取消</button
        ><button class="primary" :disabled="!scope.length" @click="confirm">
          {{ sheet === "start" ? "开始演示" : "完成" }}
        </button></template
      >
    </AgentSheet>
    <AgentSheet
      v-if="sheet === 'review' && job"
      title="审核变更方案"
      icon="ShieldQuestionMark"
      @close="sheet = undefined"
    >
      <p class="sheet-note">模拟变更 · 只修改 SW2 的上联，不会写入实际设备。</p>
      <div class="sheet-line">
        <strong>SW2 · {{ devices[1].addr }}</strong
        ><small>SSH · &lt;SW2&gt;</small>
      </div>
      <pre>{{ change }}</pre>
      <div class="scope-summary">
        <div>
          影响<span>上联接口将允许 VLAN 100 通过，可能扩大二层广播范围。</span>
        </div>
        <div>
          验证<span>重新读取两端上联配置。办公端连通性仍需另行验证。</span>
        </div>
        <div>回退<span>在同一接口撤销新增的 VLAN 100 放行规则。</span></div>
      </div>
      <label class="agent-check target-row"
        ><input v-model="approved" type="checkbox" />已核对 SW2
        和本次变更内容</label
      >
      <template #actions
        ><button @click="reject">拒绝变更</button
        ><button class="primary" :disabled="!approved" @click="approve">
          批准本次模拟
        </button></template
      >
    </AgentSheet>
    <AgentSheet
      v-if="sheet === 'file' && preview"
      title="内容预览"
      icon="LogFile"
      @close="sheet = undefined"
    >
      <strong>{{ preview.name }}</strong>
      <img
        v-if="picture"
        class="preview-picture"
        :src="picture"
        :alt="preview.name"
        @error="
          picture = '';
          fileText = '无法解析此图片，请检查格式。';
        "
      />
      <pre v-else>{{ fileText || "没有可预览的内容" }}</pre>
      <template #actions
        ><small role="status">{{ copyState || "当前窗口 · 本地预览" }}</small>
        <button v-if="preview.text" @click="exportPreview()">另存为</button>
        <template v-if="preview.text && preview.name.endsWith('.md')"
          ><button @click="exportPreview('docx')">Word</button
          ><button @click="exportPreview('xlsx')">Excel</button></template
        >
        <button v-if="preview.text" @click="copyText">复制内容</button
        ><button @click="sheet = undefined">关闭</button></template
      >
    </AgentSheet>
    <AgentSheet
      v-if="sheet === 'remove'"
      title="删除任务记录？"
      icon="Trash2"
      @close="sheet = undefined"
      >删除后无法恢复此任务的操作记录和模拟结果。
      <template #actions
        ><button @click="sheet = undefined">取消</button
        ><button class="primary" @click="remove">删除</button></template
      >
    </AgentSheet>
  </div>
</template>
