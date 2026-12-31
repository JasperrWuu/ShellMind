<script setup lang="ts">
import { computed } from "vue";
import SelectMenu from "./SelectMenu.vue";
import { treeRows, type Catalog } from "./connections";
const emit = defineEmits<{ manage: [] }>();
const props = defineProps<{
  catalog: Catalog;
  sidebar?: boolean;
  createFolder?: (parent: number, name: string) => Promise<number>;
}>();
const selected = defineModel<number>({ required: true });
const options = computed(() =>
  treeRows(props.catalog).map((row) => {
    const [value, , name] = row.folder!;
    return {
      value,
      label: props.sidebar && value === 1 ? "全部会话" : name,
      depth: row.depth,
      description: row.path,
      icon: "Folder",
    };
  }),
);
const create = computed(() =>
  props.createFolder
    ? {
        noun: "文件夹",
        submit: (name: string) => props.createFolder!(selected.value, name),
      }
    : undefined,
);
</script>
<template>
  <SelectMenu
    v-model="selected"
    :options="options"
    :label="sidebar ? '筛选会话文件夹' : '保存位置'"
    :sidebar="sidebar"
    :create="create"
    @manage="emit('manage')"
  />
</template>
