<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Checkbox as ACheckbox } from "ant-design-vue";
import { Loader2 } from "lucide-vue-next";
import {
  type Container,
  request,
  extendLogs,
  scrub,
  logCursor,
} from "./docker-client";
import DockerLogs from "./docker-logs.vue";
const props = defineProps<{
  assetId: string;
  rows: Container[];
  initial: string[];
  visible: boolean;
}>();
const selected = ref(props.initial.slice(0, 32)),
  filter = ref(""),
  paused = ref(false),
  refresh = ref(0),
  busy = ref(false);
const data = ref<Record<string, string>>({}),
  errors = ref<Record<string, string>>({});
const filtered = computed(() =>
  props.rows.filter((r) =>
    (r.compose + " " + r.name)
      .toLowerCase()
      .includes(filter.value.trim().toLowerCase()),
  ),
);
const sources = computed(() =>
  props.rows.filter((r) => selected.value.includes(r.id)),
);
const logs = computed(() => {
  const lines: { date: string; text: string }[] = [];
  for (const r of sources.value) {
    const raw = data.value[r.id];
    if (!raw) continue;
    const sourceName = scrub(r.name);
    for (const line of raw.split("\n")) {
      const stamp = line.match(/^(\d{4}-\S+Z) /)?.[1] || "";
      lines.push({
        date: stamp,
        text:
          (stamp ? stamp + " " : "") +
          "[" +
          sourceName +
          "] " +
          (stamp ? line.slice(stamp.length + 1) : line),
      });
    }
  }
  return lines
    .sort((a, b) => (a.date < b.date ? -1 : a.date > b.date ? 1 : 0))
    .slice(-2000)
    .map((r) => r.text)
    .join("\n");
});
// 每个容器独立游标。同一轮限制并发，切换标签、暂停和改变选择后丢弃旧响应。
watch(
  [sources, paused, refresh, () => props.visible],
  ([rows, hold, manual, visible], old, cleanup) => {
    let active = true,
      timer: ReturnType<typeof setTimeout> | undefined;
    cleanup(() => {
      active = false;
      clearTimeout(timer);
    });
    busy.value = false;
    for (const id of Object.keys(data.value))
      if (!selected.value.includes(id)) delete data.value[id];
    if (!visible || !rows.length || (hold && manual === old?.[2])) return;
    async function poll() {
      busy.value = true;
      const queue = rows.slice();
      const nextData = { ...data.value };
      const nextErrors: Record<string, string> = {};
      async function worker() {
        while (active && queue.length) {
          const { id } = queue.shift()!;
          const prev = data.value[id] || "";
          try {
            const next = await request<{ logs: string }>(
              props.assetId,
              "logs",
              id,
              { since: logCursor(prev) },
            );
            if (!active) return;
            nextData[id] = extendLogs(prev, scrub(next.logs));
          } catch (e) {
            if (active) nextErrors[id] = scrub(String(e));
          }
        }
      }
      await Promise.all(
        Array.from({ length: Math.min(3, rows.length) }, worker),
      );
      if (!active) return;
      data.value = nextData;
      errors.value = nextErrors;
      busy.value = false;
      if (!hold) timer = setTimeout(poll, 2000);
    }
    void poll();
  },
  { immediate: true },
);
</script>
<template>
  <div class="docker-layout">
    <aside class="docker-list">
      <input
        class="op-text"
        type="search"
        v-model="filter"
        aria-label="筛选日志来源"
        placeholder="搜索项目、容器"
      />
      <div class="op-line">
        <button @click="selected = filtered.slice(0, 32).map((c) => c.id)">
          选中筛选结果</button
        ><button @click="selected = []">清空</button>
      </div>
      <div v-for="c in filtered" :key="c.id" class="source">
        <a-checkbox
          :checked="selected.includes(c.id)"
          :disabled="selected.length >= 32 && !selected.includes(c.id)"
          @change="
            selected = selected.includes(c.id)
              ? selected.filter((id) => id !== c.id)
              : [...selected, c.id]
          "
          >{{ scrub(c.name) }}</a-checkbox><small>{{
          scrub(c.compose || "独立容器")
        }}</small>
      </div>
    </aside>
    <div class="container-detail">
      <div class="op-line">
        <h2>日志中心</h2>
        <small
          >{{ sources.length }} / 32 个来源 ·
          {{ paused ? "已暂停" : "每轮间隔 2 秒" }} · 最近 2000 行</small
        ><Loader2 v-if="busy" class="op-loader" />
      </div>
      <p
        v-for="c in sources.filter((c) => errors[c.id])"
        :key="c.id"
        role="alert"
        class="failure"
      >
        {{ scrub(c.name) }} · {{ errors[c.id] }}
      </p>
      <DockerLogs
        v-if="sources.length"
        :logs="logs"
        :busy="busy"
        :paused="paused"
        @pause="paused = !paused"
        @refresh="refresh++"
      />
      <p v-else>从左侧勾选容器，按时间合并日志。</p>
    </div>
  </div>
</template>
<style scoped>
.source {
  padding: var(--gap);
  overflow-wrap: anywhere;
}
.source small {
  display: block;
  padding-left: var(--lg);
}
aside input {
  width: 100%;
}
.op-line {
  margin-block: var(--gap);
  flex-wrap: wrap;
}
.op-line button {
  width: auto;
}
.container-detail :deep(pre) {
  max-height: 65vh;
}
</style>
