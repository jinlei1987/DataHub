<script setup lang="ts">
import {
  ChevronDown,
  ChevronRight,
  FolderClosed,
  FolderOpen,
  Plus,
} from "lucide-vue-next";

defineProps<{
  environment: string;
  label: string;
  count: number;
  expanded: boolean;
  addLabel: string;
}>();
defineEmits<{ toggle: []; add: [] }>();
</script>

<template>
  <div class="resource-group">
    <button
      :aria-label="environment + label"
      :aria-expanded="expanded"
      @click="$emit('toggle')"
    >
      <component class="arrow" :is="expanded ? ChevronDown : ChevronRight" />
      <component :is="expanded ? FolderOpen : FolderClosed" />
      {{ label }}<small>{{ count }}</small>
    </button>
    <button
      :title="environment + addLabel"
      :aria-label="environment + addLabel"
      @click="$emit('add')"
    >
      <Plus />
    </button>
  </div>
  <slot v-if="expanded" />
</template>
