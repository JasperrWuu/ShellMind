<script setup lang="ts">
import { menuKeys } from "./cardKeys";
import { computed } from "vue";
import type { Session } from "./terminal";
import { address } from "./connections";
import Icon from "./Icon.vue";

const { tab } = defineProps<{ tab: Session }>();
const emit = defineEmits<{
  retry: [];
  edit: [];
  copy: [string];
  error: [unknown];
}>();
const state = tab.state;
const endpoint = computed(() => address(tab.profile.config));
const destination = computed(() => {
  const c = tab.profile.config;
  return "user" in c && c.user ? c.user + "@" + endpoint.value : endpoint.value;
});
const waiting = computed(() => state.status === "正在连接");
const timeout = computed(() => state.error.endsWith("连接超时"));
</script>
<template>
  <div
    v-if="state.challenge"
    class="trust"
    tabindex="-1"
    @keydown="menuKeys"
    role="dialog"
    :aria-label="
      state.challenge.certificateError ? '验证远程桌面证书' : '首次连接此主机'
    "
  >
    <h2>
      <Icon name="ShieldQuestionMark" />{{
        state.challenge.certificateError
          ? "远程桌面证书验证失败"
          : "首次连接此主机"
      }}
    </h2>
    <p v-if="state.challenge.certificateError" class="cert-error">
      {{ state.challenge.certificateError }}
    </p>
    <p>请通过可信渠道核对指纹，确认无误后再继续。</p>
    <div class="identity">
      {{ endpoint }}<span>{{ state.challenge.algorithm }}</span>
    </div>
    <div class="fingerprint">
      <code>{{ state.challenge.fingerprint }}</code>
      <button
        aria-label="复制指纹"
        title="复制指纹"
        @click="emit('copy', state.challenge.fingerprint)"
      >
        <Icon name="Copy" />
      </button>
    </div>
    <div class="actions">
      <button class="cancel" @click="tab.answer(state.challenge, false)">
        取消
      </button>
      <button class="primary" @click="tab.answer(state.challenge, true)">
        {{
          state.challenge.certificateError ? "仅本次信任并连接" : "信任并连接"
        }}
      </button>
    </div>
  </div>
  <div
    v-else-if="state.status === '已连接' && state.error"
    class="notice"
    role="alert"
  >
    <Icon name="TriangleAlert" />
    <div>{{ state.error }}</div>
    <button aria-label="关闭提示" @click="state.error = ''">
      <Icon name="X" />
    </button>
  </div>
  <div
    v-else-if="
      waiting || state.status === '已断开' || state.status === '连接失败'
    "
    role="status"
    :class="
      state.history || (waiting && tab.profile.config.kind === 'RDP')
        ? 'notice'
        : 'splash'
    "
  >
    <Icon v-if="waiting" class="loader" name="LoaderCircle" />
    <Icon
      v-else
      :name="
        timeout
          ? 'Clock3'
          : state.status === '连接失败'
            ? 'CircleAlert'
            : 'Unplug'
      "
    />
    <div class="summary">
      <strong v-if="waiting"
        >{{
          tab.profile.config.kind === "RDP"
            ? tab.rdp.info.phase || "正在连接"
            : "正在连接"
        }}
        {{ tab.label }}</strong
      >
      <strong v-else-if="state.status === '连接失败'">{{
        timeout ? "连接超时" : "连接失败"
      }}</strong>
      <strong v-else>{{
        state.error
          ? "与 " + tab.label + " 的连接已中断"
          : "已断开 " + tab.label
      }}</strong>
      <p v-if="waiting">{{ destination }}</p>
      <p v-else-if="timeout">{{ endpoint }} 未响应。请检查网络或目标端口。</p>
      <p v-else-if="state.error">{{ state.error }}</p>
      <p v-if="state.history && state.history !== endpoint">
        历史输出来自 {{ state.history }}
      </p>
      <p v-else-if="state.history && !waiting">终端输出已保留。</p>
      <p
        v-else-if="
          !state.history && !waiting && !timeout && tab.label !== endpoint
        "
      >
        {{ endpoint }}
      </p>
    </div>
    <div class="options">
      <button
        v-if="waiting"
        class="secondary"
        @click="tab.stop(false).catch((e) => emit('error', e))"
      >
        取消连接
      </button>
      <template v-else>
        <button class="secondary" @click="emit('edit')">编辑连接</button>
        <button class="primary" @click="emit('retry')">
          <Icon name="RefreshCw" />{{
            state.status === "连接失败" ? "重试" : "重新连接"
          }}
        </button>
      </template>
    </div>
  </div>
</template>
<style scoped>
.identity,
.fingerprint,
.options,
.notice {
  display: flex;
  align-items: center;
  gap: 10px;
}
.identity,
.fingerprint,
.notice p {
  font-size: 13px;
}
.identity {
  color: var(--muted);
  margin-bottom: 10px;
}
.identity span {
  border-left: 1px solid var(--border);
  padding-left: 10px;
}
.fingerprint {
  border-radius: 6px;
  background: var(--side);
  border: 1px solid var(--line);
  padding: 5px 6px 5px 12px;
}
.fingerprint code {
  overflow-wrap: anywhere;
  font-family: Consolas, monospace;
  user-select: text;
  flex: 1;
  min-width: 0;
}
.fingerprint button {
  color: var(--muted);
}
.trust {
  max-width: 95%;
  overflow-wrap: anywhere;
  width: 556px;
  max-height: 95%;
  overflow: auto;
}
.trust .actions {
  margin-top: 20px;
}
.splash {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: safe center;
  text-align: center;
  gap: 22px;
  padding: 24px;
  overflow: auto;
  overflow-wrap: anywhere;
}
.splash > i,
.splash > i :deep(svg) {
  width: 38px;
  height: 38px;
  color: var(--accent);
}
.splash strong {
  font-size: 20px;
  font-weight: 500;
}
.splash p {
  margin: 12px 0 8px;
  color: var(--muted);
}
.splash button {
  min-width: 108px;
}
.notice {
  margin: 8px 20px 16px;
  padding: 15px 18px;
  background: var(--warnBg);
  border-radius: 7px;
  color: var(--warn);
  width: min(680px, 100% - 40px);
  max-height: 48%;
  overflow: auto;
  flex-wrap: wrap;
  overflow-wrap: anywhere;
}
.notice strong {
  font-weight: 500;
  font-size: 15px;
}
.notice p {
  margin: 4px 0 0;
}
.summary {
  max-width: 100%;
  min-width: 0;
}
.notice .summary {
  flex: 1 1 200px;
}
.options,
.notice button:last-child {
  margin-left: auto;
}
.splash .options {
  margin-left: 0;
}
.notice .secondary {
  color: var(--ink);
  background: var(--white);
}
.desktop .notice {
  min-height: 58px;
  padding-block: 8px;
  margin-block: 4px;
}
@media (prefers-reduced-motion: no-preference) {
  .loader {
    animation: spin 1.2s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
}
</style>
