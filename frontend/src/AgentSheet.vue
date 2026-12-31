<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount } from "vue";
import { openCard } from "./cardKeys";
import Icon from "./Icon.vue";
defineProps<{ title: string; icon: string }>();
defineEmits<{ close: [] }>();
const dialog = ref<HTMLDialogElement>();
onMounted(() => openCard(dialog.value));
onBeforeUnmount(() => dialog.value?.close?.());
</script>
<template>
  <dialog
    ref="dialog"
    class="agent-dialog agent-sheet"
    tabindex="-1"
    :aria-label="title"
    @cancel.prevent="$emit('close')"
    @keydown.esc.stop
  >
    <h2>
      <Icon :name="icon" />{{ title
      }}<button
        title="关闭"
        :aria-label="'关闭' + title"
        @click="$emit('close')"
      >
        <Icon name="X" />
      </button>
    </h2>
    <slot name="head" />
    <div class="sheet-body"><slot /></div>
    <div class="actions"><slot name="actions" /></div>
  </dialog>
</template>
