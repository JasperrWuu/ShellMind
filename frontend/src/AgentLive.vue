<script setup lang="ts">
import { ref, watch, nextTick } from "vue";
import { ended, type LiveJob } from "./liveAgent";
import { modes, type Resource } from "./agentPreview";
import AgentSheet from "./AgentSheet.vue";
import Icon from "./Icon.vue";
const props = defineProps<{ job: LiveJob }>();
const emit = defineEmits<{
  stop: [state: string];
  resume: [];
  resolve: [ok: boolean];
  show: [file: Resource];
  modal: [open: boolean];
}>();
const feed = ref<HTMLElement>(),
  review = ref(false);
watch(
  () => props.job.pending,
  () => (review.value = false),
);
watch(review, (open) => emit("modal", open), { flush: "sync" });
watch(
  () => [props.job.steps.length, props.job.state],
  async () => {
    await nextTick();
    const el = feed.value;
    if (el) el.scrollTop = el.scrollHeight;
  },
);
function report() {
  const j = props.job;
  emit("show", {
    name: "任务报告.md",
    text: [
      "# " + j.title,
      j.created,
      j.devices.map((d) => d.key + " · " + d.name).join("\n"),
      ...j.steps.map(
        (s) => "## " + s.label + "\n" + s.detail + "\n" + s.result,
      ),
      j.summary,
    ].join("\n\n"),
  });
}
</script>
<template>
  <div class="task-bar">
    <span>真实任务</span><span>{{ modes[job.mode].name }}</span
    ><button
      class="quiet"
      :aria-pressed="job.follow"
      @click="job.follow = !job.follow"
    >
      <Icon :name="job.follow ? 'Check' : 'Eye'" />跟随 Agent
    </button>
  </div>
  <div class="task-feed" ref="feed">
    <div class="instruction">{{ job.title }}</div>
    <div class="agent-byline">
      <Icon name="Sparkles" /><strong>{{
        job.endpoint ? job.model : "本机 Python"
      }}</strong>
    </div>
    <div class="timeline">
      <details v-for="(s, i) in job.steps" :key="i" class="live-step">
        <summary class="step">
          <Icon :name="s.pending ? 'Clock3' : 'LogFile'" /><span>{{
            s.label
          }}</span
          ><small>{{ s.pending ? "处理中" : s.ms + " ms" }}</small>
        </summary>
        <div class="step-detail">
          <small>请求</small>
          <pre tabindex="0">{{ s.detail }}</pre>
          <small>结果</small>
          <pre tabindex="0">{{ s.result || "等待返回…" }}</pre>
        </div>
        <button v-if="s.file" class="quiet" @click="emit('show', s.file)">
          预览及保存 {{ s.file.name }}
        </button>
      </details>
    </div>
    <div
      class="run-info"
      role="status"
      :class="{ running: job.state === '运行中' }"
    >
      <Icon
        :name="
          job.pending
            ? 'ShieldQuestionMark'
            : ended(job)
              ? 'CircleCheck'
              : job.state === '运行中'
                ? 'LoaderCircle'
                : 'Clock3'
        "
      /><strong>{{ job.state }}</strong
      ><small>{{ job.steps.length }} 步</small>
    </div>
    <div class="task-text live-summary">
      {{
        job.summary ||
        job.pending?.title ||
        (job.state === "运行中" ? "正在处理…" : "")
      }}
    </div>
  </div>
  <div class="task-controls">
    <div class="sheet-line" v-if="job.pending">
      <button class="quiet" @click="emit('resolve', false)">拒绝</button
      ><button class="primary" @click="review = true">审核详情</button>
    </div>
    <div class="sheet-line" v-if="ended(job)">
      <button class="secondary" @click="report">查看报告</button
      ><button v-if="job.endpoint" class="quiet" @click="emit('resume')">
        继续追问
      </button>
    </div>
    <div class="sheet-line" v-else-if="job.state !== '停止中'">
      <template v-if="['已暂停', '已接管', '待恢复'].includes(job.state)">
        <button class="secondary" @click="report">查看记录</button
        ><button v-if="job.endpoint" @click="emit('resume')">核对并继续</button>
      </template>
      <template v-else>
        <button @click="emit('stop', '已暂停')">暂停</button
        ><button @click="emit('stop', '已接管')">接管</button>
      </template>
      <button class="stop" @click="emit('stop', '已停止')">
        <Icon name="Square" />停止
      </button>
    </div>
    <div
      v-if="job.endpoint && job.state !== '停止中'"
      class="compose-box inline"
    >
      <textarea
        aria-label="补充要求"
        v-model="job.note"
        rows="2"
        maxlength="3000"
        placeholder="补充要求，暂停后重新核对…"
        @input="
          !ended(job) &&
          !['已暂停', '待恢复', '已接管'].includes(job.state) &&
          emit('stop', '已暂停')
        "
      />
    </div>
  </div>
  <AgentSheet
    v-if="review && job.pending"
    :title="job.pending.title"
    icon="ShieldQuestionMark"
    @close="review = false"
  >
    <template v-if="job.pending.command">
      <small>{{ job.pending.prompt }}</small>
      <pre class="review-command">{{ job.pending.command }}</pre>
      <p class="live-summary">{{ job.pending.detail }}</p>
      <p class="sheet-note">
        将写入真实会话。仅批准上方这一条命令，执行后可能无法撤回。
      </p>
    </template>
    <pre v-else>{{ job.pending.detail }}</pre>
    <template #actions
      ><button @click="review = false">返回</button
      ><button
        @click="
          review = false;
          emit('resolve', false);
        "
      >
        拒绝</button
      ><button
        class="primary"
        @click="
          review = false;
          emit('resolve', true);
        "
      >
        仅批准本次
      </button></template
    >
  </AgentSheet>
</template>
