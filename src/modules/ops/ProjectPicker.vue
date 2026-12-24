<script setup lang="ts">
import { Select as ASelect, Button as AButton } from "ant-design-vue";
import { Plus } from "lucide-vue-next";
import { mask } from "../../api/privacy";
import { useOps } from "../../stores/ops";
const hub = useOps();
const props = withDefaults(
  defineProps<{ label?: string; disabled: boolean; modelValue: string }>(),
  { label: "所属项目" },
);
const emit = defineEmits<{ "update:modelValue": [string] }>();
function choose(id: string) {
  if (!props.disabled && hub.hasProject(id)) emit("update:modelValue", id);
}
</script>
<template>
  <div class="project-field">
    <div class="project-label">
      <span>{{ label }}</span>
      <a-button
        :disabled="disabled"
        type="link"
        size="small"
        @click="hub.requestProject(choose)"
      >
        <Plus aria-hidden="true" />新建项目
      </a-button>
    </div>
    <a-select
      :aria-label="label"
      :disabled="disabled"
      :value="hub.hasProject(modelValue) ? modelValue : undefined"
      show-search
      option-filter-prop="label"
      placeholder="请选择项目"
      :options="
        hub.resourceProjects.map((p) => ({ value: p.id, label: mask(p.name) }))
      "
      @change="(v) => choose(String(v))"
    />
  </div>
</template>
<style scoped>
.project-field {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--gap);
  color: var(--text);
  font-size: var(--font);
}
.project-label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  line-height: var(--xl);
}
.project-field .ant-select {
  min-width: 0;
  width: 100%;
}
.project-label .ant-btn {
  display: inline-flex;
  align-items: center;
  gap: var(--sm);
  height: var(--xl);
  font-size: var(--small);
  padding: 0;
}
</style>
