<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../../api/client";
import { message } from "ant-design-vue";
import { Download, RefreshCw } from "lucide-vue-next";
import { Checkbox as ACheckbox } from "ant-design-vue";
const props = withDefaults(
  defineProps<{ logs: string; busy: boolean; paused?: boolean }>(),
  { paused: undefined },
);
defineEmits<{ refresh: []; pause: [] }>();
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
async function download() {
  try {
    if (
      await api<boolean>("export_csv", {
        content: lines.value.join("\n"),
        log: true,
      })
    )
      message.success("已保存筛选后的日志");
  } catch (e) {
    message.error(String(e));
  }
}
function pieces(line: string) {
  const term = search.value.trim();
  if (!term) return [line];
  const parts: string[] = [];
  const lower = line.toLowerCase(),
    key = term.toLowerCase();
  let from = 0,
    index = lower.indexOf(key);
  while (index !== -1) {
    parts.push(line.slice(from, index), line.slice(index, index + key.length));
    from = index + key.length;
    index = lower.indexOf(key, from);
  }
  parts.push(line.slice(from));
  return parts;
}
function level(line: string) {
  return /\b(error|fatal|panic)\b/i.test(line)
    ? "bad"
    : /\bwarn(ing)?\b/i.test(line)
      ? "warn"
      : /\binfo\b/i.test(line)
        ? "info"
        : "";
}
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
    <button v-if="paused !== undefined" @click="$emit('pause')">
      {{ paused ? "继续追踪" : "暂停追踪" }}
    </button>
    <button
      title="下载筛选后的日志"
      aria-label="下载日志"
      :disabled="!lines.length"
      @click="download"
    >
      <Download />
    </button>
    <a-checkbox v-model:checked="follow" title="刷新日志时滚动到末行"
      >自动滚动</a-checkbox
    >
    <button
      v-if="paused !== undefined"
      title="刷新日志"
      aria-label="刷新日志"
      :disabled="busy"
      @click="$emit('refresh')"
    >
      <RefreshCw />
    </button>
  </div>
  <pre
    ref="viewer"
    tabindex="0"
  ><template v-if="lines.length"><span v-for="(line,i) in lines" :key="i" :class="level(line)"><template v-for="(part,j) in pieces(line)" :key="j"><mark v-if="j%2">{{part}}</mark><template v-else>{{part}}</template></template>{{i===lines.length-1?'':'\n'}}</span></template><template v-else>{{logs ? "没有匹配的日志" : "暂无日志"}}</template></pre>
</template>
<style scoped>
.log-tools {
  flex-wrap: wrap;
}
pre {
  max-height: 45vh;
  overflow: auto;
}
mark {
  background: var(--tint);
  color: var(--accent);
  font-weight: bold;
}
.bad {
  color: var(--red);
}
.warn {
  color: var(--orange, var(--accent));
  font-weight: 600;
}
.info {
  color: var(--green);
}
</style>
