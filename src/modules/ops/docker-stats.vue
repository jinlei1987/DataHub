<script setup lang="ts">
import { computed, ref } from "vue";
import { Segmented as ASegmented } from "ant-design-vue";
import type { Sample } from "./docker-metrics";
const props = defineProps<{ history: Sample[]; paused: boolean }>();
defineEmits<{ pause: [] }>();
const range = ref("5 分钟"),
  cursor = ref<number>();
const end = computed(() => props.history.at(-1)?.time || 0);
const rows = computed(() =>
  props.history.filter(
    (r) => r.time >= end.value - parseInt(range.value) * 60000,
  ),
);
const start = computed(() => rows.value[0]?.time || 0);
const focus = computed(() =>
  cursor.value == null
    ? rows.value.at(-1)
    : rows.value.reduce((a, b) =>
        Math.abs(b.time - cursor.value!) < Math.abs(a.time - cursor.value!)
          ? b
          : a,
      ),
);
function x(t: number) {
  return (300 * (t - start.value)) / Math.max(1, end.value - start.value);
}
function hover(e: PointerEvent) {
  const rect = (e.currentTarget as SVGElement).getBoundingClientRect();
  cursor.value =
    start.value +
    ((end.value - start.value) * (e.clientX - rect.left)) / rect.width;
}
function stamp(t: number) {
  return new Date(t).toLocaleTimeString("zh-CN", { hour12: false });
}
function value(i: number) {
  const v = focus.value?.values[i];
  if (v == null) return "—";
  if (i < 2) return v.toFixed(1) + "%";
  const unit = Math.min(
    3,
    Math.floor(Math.log(Math.max(1, v)) / Math.log(1024)),
  );
  return (
    (v / 1024 ** unit).toFixed(1) +
    " " +
    ["B", "KiB", "MiB", "GiB"][unit] +
    "/s"
  );
}
const charts = computed(() =>
  [
    { label: "CPU", cols: [0] },
    { label: "内存", cols: [1] },
    { label: "网络 · 收 / 发", cols: [2, 3] },
    { label: "磁盘 · 读 / 写", cols: [4, 5] },
  ].map((c) => {
    const max = Math.max(
      c.cols[0] < 2 ? 100 : 1,
      ...rows.value.flatMap((r) => c.cols.map((i) => r.values[i] || 0)),
    );
    return {
      ...c,
      maxValue: Math.max(0, ...rows.value.map((r) => r.values[0] || 0)).toFixed(
        1,
      ),
      paths: c.cols.map((i) =>
        rows.value
          .map((r, j) => {
            const v = r.values[i],
              prev = rows.value[j - 1];
            if (v === null) return "";
            return (
              (prev && prev.values[i] != null && r.time - prev.time <= 12000
                ? "L"
                : "M") +
              x(r.time) +
              "," +
              (55 - (52 * v) / max)
            );
          })
          .join(" "),
      ),
      max,
    };
  }),
);
</script>
<template>
  <template v-if="focus">
    <div class="op-line range">
      <a-segmented
        v-model:value="range"
        :options="['1 分钟', '5 分钟', '15 分钟', '30 分钟']"
      /><button @click="$emit('pause')">
        {{ paused ? "继续采样" : "暂停采样" }}</button
      ><span class="spacer" /><small
        >{{ stamp(focus.time) }} · {{ rows.length }} 次采样</small
      >
    </div>
    <div class="meters">
      <section v-for="c in charts" :key="c.label">
        <small>{{ c.label }}</small><strong>{{
          c.cols.map(value).join(" / ")
        }}</strong>
        <small v-if="c.cols[0] === 0">窗口峰值 {{ c.maxValue }}%</small>
        <small v-else-if="c.cols[0] === 1">{{ focus.raw.MemUsage }}</small>
        <small v-else-if="c.cols.length === 2"
          >累计
          {{ c.cols[0] === 2 ? focus.raw.NetIO : focus.raw.BlockIO }}</small
        >
        <svg
          viewBox="0 0 300 60"
          preserveAspectRatio="none"
          @pointermove="hover"
          @pointerleave="cursor = undefined"
        >
          <path
            v-for="(d, i) in c.paths"
            :key="i"
            :d="d"
            stroke-width="2"
            fill="none"
            vector-effect="non-scaling-stroke"
          />
          <line :x1="x(focus.time)" :x2="x(focus.time)" y1="0" y2="60" />
          <template v-for="i in c.cols" :key="i">
            <circle
              v-if="focus.values[i] != null"
              :cx="x(focus.time)"
              :cy="55 - (52 * (focus.values[i] || 0)) / c.max"
              r="2.5"
            />
          </template>
        </svg>
        <div class="op-line">
          <small>{{ stamp(start) }}</small><span class="spacer" /><small>{{
            stamp(end)
          }}</small>
        </div>
      </section>
    </div>
    <small
      >在当前 Docker 标签页内保留最近 30
      分钟的采样。切到后台暂停采集，空白表示未采样。悬停查看对应时刻。</small
    >
  </template>
</template>
<style scoped>
.meters {
  display: grid;
  grid-template-columns: repeat(
    auto-fit,
    minmax(min(100%, var(--op-input)), 1fr)
  );
  gap: var(--pad);
  margin-bottom: var(--pad);
}
section {
  background: var(--wash);
  border-radius: var(--op-round);
  padding: var(--pad);
}
strong {
  display: block;
  font-size: var(--lg);
  font-variant-numeric: tabular-nums;
}
svg {
  width: 100%;
  height: var(--op-preview);
  stroke: var(--accent);
  margin-top: var(--pad);
}
path + path {
  stroke: var(--green);
}
.range {
  flex-wrap: wrap;
  margin-bottom: var(--pad);
}
svg {
  cursor: crosshair;
}
line {
  stroke: var(--secondary);
  opacity: 0.5;
}
circle {
  fill: var(--accent);
}
circle + circle {
  fill: var(--green);
}
</style>
