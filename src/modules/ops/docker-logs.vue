<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { RefreshCw } from "lucide-vue-next";
import { Checkbox as ACheckbox } from "ant-design-vue";
const props = defineProps<{ logs: string; busy: boolean }>();
defineEmits<{ refresh: [] }>();
const search = ref(""),
  follow = ref(true),
  viewer = ref<HTMLElement>();
const lines = computed(() => {
  const q = search.value.trim().toLowerCase();
  return props.logs
    ? props.logs
        .split("\n")
        .filter((line) => !q || line.toLowerCase().includes(q))
    : [];
});
function scroll() {
  const el = viewer.value;
  if (el && follow.value) el.scrollTop = el.scrollHeight;
}
onMounted(scroll);
watch([lines, follow, () => props.busy], scroll, { flush: "post" });
</script>
<template>
  <div class="op-line log-tools">
    <input
      class="op-text"
      type="search"
      aria-label="搜索日志"
      placeholder="搜索日志"
      v-model="search"
    />
    <small>{{ lines.length }} 行</small><span class="spacer" />
    <a-checkbox v-model:checked="follow" title="刷新日志时滚动到末行"
      >自动滚动</a-checkbox
    >
    <button
      title="刷新日志"
      aria-label="刷新日志"
      :disabled="busy"
      @click="$emit('refresh')"
    >
      <RefreshCw />
    </button>
  </div>
  <pre ref="viewer" tabindex="0">{{
    lines.join("\n") || (logs ? "没有匹配的日志" : "暂无日志")
  }}</pre>
</template>
<style scoped>
.log-tools {
  flex-wrap: wrap;
}
pre {
  max-height: 45vh;
  overflow: auto;
}
</style>
