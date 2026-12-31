<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { AgentConfig } from "./agent";
import { insecureReceiver } from "./agent";
import { openCard } from "./cardKeys";
import Icon from "./Icon.vue";
const props = defineProps<{ config?: AgentConfig }>();
const emit = defineEmits<{ close: []; saved: [config: AgentConfig] }>();
const dialog = ref<HTMLDialogElement>();
const address = ref(props.config?.endpoint ?? "");
const models = ref(props.config?.models.join(", ") ?? "");
const key = ref("");
const remove = ref(false);
const pending = ref(false),
  error = ref("");
const existing = computed(
  () => props.config?.hasKey && address.value.trim() === props.config.endpoint,
);
onMounted(() => openCard(dialog.value));
async function save() {
  if (pending.value) return;
  const ids = [...new Set(models.value.split(/[,，\s]+/).filter(Boolean))];
  if (!ids.length) {
    error.value = "请填写至少一个模型 ID";
    return;
  }
  pending.value = true;
  try {
    const config = await invoke<AgentConfig>("save_agent", {
      address: address.value.trim(),
      models: ids,
      key: key.value.trim() || (existing.value && !remove.value ? null : ""),
    });
    key.value = "";
    emit("saved", config);
  } catch (e) {
    error.value = String(e);
  } finally {
    pending.value = false;
  }
}
</script>
<template>
  <dialog
    ref="dialog"
    tabindex="-1"
    aria-labelledby="agent-config-title"
    @cancel.prevent="!pending && emit('close')"
  >
    <h2 id="agent-config-title">
      <Icon name="Sparkles" />模型设置<button
        aria-label="关闭模型设置"
        :disabled="pending"
        @click="emit('close')"
      >
        <Icon name="X" />
      </button>
    </h2>
    <form @submit.prevent="save">
      <label
        >API 地址<input
          type="url"
          v-model="address"
          placeholder="https://api.openai.com/v1"
          maxlength="2048"
          required
          spellcheck="false"
          autocomplete="off"
        />
        <small>支持 HTTP 和 HTTPS。自动补全 /chat/completions。</small>
        <small v-if="insecureReceiver(address)" class="notice"
          >连接未加密，首次发送前需确认接收地址。</small
        ></label
      >
      <label
        >API 密钥<input
          type="password"
          v-model="key"
          :placeholder="
            existing && !remove
              ? '已保存，留空保留原密钥'
              : '仅在服务需要认证时填写'
          "
          autocomplete="new-password"
          maxlength="4096"
          spellcheck="false"
        />
        <small v-if="config?.hasKey && !existing"
          >更换地址后需重新填写密钥，保存时会清除原密钥。</small
        >
        <small v-else>密钥由 Windows 加密保存在本地仓库。</small></label
      >
      <button
        type="button"
        class="clear"
        v-if="existing && !key"
        @click="remove = !remove"
      >
        <Icon :name="remove ? 'RotateCw' : 'Trash2'" />{{
          remove ? "保存时清除密钥，点击撤销" : "清除已保存的密钥"
        }}
      </button>
      <label
        >模型 ID<input
          v-model="models"
          placeholder="填写服务提供的模型 ID，多个用逗号分隔"
          required
          spellcheck="false"
      /></label>
      <p v-if="config && address.trim() !== config.endpoint" class="notice">
        <Icon name="Info" />更换接口后将清空当前窗口的对话。
      </p>
      <p v-if="error" class="notice" role="alert">
        <Icon name="CircleAlert" />{{ error }}
      </p>
      <div class="actions">
        <button type="button" :disabled="pending" @click="emit('close')">
          取消</button
        ><button class="primary" :disabled="pending">
          {{ pending ? "保存中…" : "保存" }}
        </button>
      </div>
    </form>
  </dialog>
</template>
<style scoped>
dialog {
  max-height: calc(100vh - 32px);
}
label {
  font-size: 13px;
}
input {
  font-size: 14px;
}
small {
  display: block;
  margin-top: 6px;
  color: var(--muted);
  font-size: 12px;
}
.clear {
  color: var(--accent);
  font-size: 13px;
  gap: 6px;
  margin: -10px 0;
}
.notice {
  gap: 8px;
  font-size: 13px;
}
</style>
