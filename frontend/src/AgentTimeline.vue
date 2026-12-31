<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import {
  labels,
  conclusion,
  devices,
  examples,
  scriptFor,
  type Job,
  type Resource,
} from "./agentPreview";
import logo from "../../ShellMind-MVP/03-Assets/ShellMind-Cat.svg";
const props = defineProps<{ job: Job }>();
defineEmits<{
  review: [];
  reject: [];
  resume: [];
  python: [];
  offline: [];
  preview: [resource: Resource];
}>();
const open = ref<number[]>([]),
  expanded = ref(false);
const next = computed(() => props.job.steps[props.job.cursor]);
const groups = computed(() =>
  props.job.targets.map((d) => {
    const steps = props.job.steps.filter(
      (s) => s.device === d && !s.change && s.group,
    );
    return {
      name: devices[d].name,
      done: steps.filter((s) => props.job.steps.indexOf(s) < props.job.cursor)
        .length,
      total: steps.length,
    };
  }),
);
function toggle(i: number) {
  if (open.value.includes(i)) open.value = open.value.filter((n) => n !== i);
  else open.value.push(i);
}
</script>
<template>
  <div class="instruction">
    {{ job.title
    }}<button v-for="(f, i) of job.files" :key="i" @click="$emit('preview', f)">
      <Icon name="LogFile" /><span>{{ f.name }}</span>
    </button>
  </div>
  <div class="agent-byline">
    <img :src="logo" width="22" height="22" alt="" /><strong>{{
      examples[job.scenario].label
    }}</strong>
  </div>
  <div class="timeline">
    <button
      class="step"
      @click="expanded = !expanded"
      :aria-expanded="expanded"
    >
      <Icon name="Panes" /><span>{{ job.targets.length }} 个子任务</span
      ><Icon name="ChevronRight" />
    </button>
    <Transition name="unfold"
      ><div v-if="expanded" class="subtasks">
        <button
          v-for="(g, idx) in groups"
          :key="g.name"
          :aria-pressed="job.selected === job.targets[idx]"
          :title="'定位 ' + g.name + ' 并展开回显'"
          @click="
            job.follow = false;
            job.selected = job.targets[idx];
            open = job.steps.flatMap((s, i) =>
              s.device === job.selected && i < job.cursor ? [i] : [],
            );
          "
        >
          {{ g.name }} · {{ job.scenario === 2 ? "脚本采集" : "接口检查"
          }}<small>{{ g.done }} / {{ g.total }}</small>
        </button>
      </div></Transition
    >
    <button
      v-if="job.scenario === 2"
      class="step"
      @click="
        $emit('preview', {
          name: 'CPU 采集示例.py',
          text: scriptFor(job.targets),
        })
      "
    >
      <Icon name="LogFile" /><span>查看 Python 示例</span
      ><Icon name="ChevronRight" />
    </button>
    <template v-for="(s, i) of job.steps.slice(0, job.cursor)" :key="i">
      <button
        class="step done"
        @click="toggle(i)"
        :aria-expanded="open.includes(i)"
      >
        <Icon name="CircleCheck" /><span
          >{{ devices[s.device].name }} · {{ s.title }}</span
        ><small>{{ s.ms >= 1000 ? s.ms / 1000 + " s" : s.ms + " ms" }}</small
        ><Icon name="ChevronRight" />
      </button>
      <Transition name="unfold"
        ><div v-if="open.includes(i)" class="step-detail">
          <small>SSH · {{ devices[s.device].addr }}</small>
          <pre
            tabindex="0"
            aria-label="命令及回显"
          ><span>&lt;{{devices[s.device].name}}&gt;</span>{{s.command}}
{{s.output}}</pre>
        </div></Transition
      >
    </template>
  </div>
  <div class="run-info" :class="job.status" role="status">
    <Icon
      :name="
        job.status === 'running' || job.status === 'stopping'
          ? 'LoaderCircle'
          : job.status === 'done'
            ? 'CircleCheck'
            : job.status === 'review'
              ? 'ShieldQuestionMark'
              : job.status === 'offline'
                ? 'Unplug'
                : 'Clock3'
      "
    />
    <strong>{{ labels[job.status] }}</strong>
    <small>{{ job.cursor }} / {{ job.steps.length }} 步</small>
  </div>
  <div class="task-text" :key="job.status">
    <template v-if="job.status === 'review'">
      SW2 的上联未放行 VLAN 100。建议仅修改 SW2，保留 SW1 的现有配置。
      <div class="review-actions">
        <button class="quiet" @click="$emit('reject')">拒绝</button
        ><button class="primary" @click="$emit('review')">审核方案</button>
      </div>
    </template>
    <template v-else-if="job.status === 'running' && next">
      正在{{ next.title }} · {{ devices[next.device].name }}
      <button class="quiet" @click="$emit('offline')">模拟断线</button>
    </template>
    <template v-else-if="job.status === 'offline'"
      >连接中断，已保留回显。恢复时将先核对设备状态。
      <button class="quiet" @click="$emit('resume')">
        模拟恢复连接
      </button></template
    >
    <template v-else-if="job.status === 'taken'"
      >已交还人工控制。继续任务前将重新观察设备状态。</template
    >
    <template v-else-if="job.status === 'queued'"
      >正在等待其他任务释放模拟会话。</template
    >
    <template v-else-if="job.status === 'paused'"
      >后续步骤已暂停。演示使用固定流程，不会解析补充要求。</template
    >
    <template v-else-if="job.status === 'stopping'"
      >正在取消后续步骤，保留已完成的回显。</template
    >
    <template v-else-if="job.status === 'stopped'"
      >后续步骤已取消，已完成的操作记录仍可查看。</template
    >
    <template v-else-if="job.status === 'done'"
      >{{ conclusion(job) }}
      <button v-if="job.scenario === 2" class="quiet" @click="$emit('python')">
        打开 Python 工具
      </button>
    </template>
  </div>
  <div v-for="(note, i) in job.notes" :key="i" class="task-note">
    {{ note }}
  </div>
</template>
