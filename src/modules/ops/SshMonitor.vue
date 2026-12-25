<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId, watch } from "vue";
import {
  ArrowDown,
  ArrowUp,
  Cpu,
  HardDrive,
  MemoryStick,
  Network,
  RefreshCw,
  Server,
} from "lucide-vue-next";
import { api } from "../../api/client";

defineEmits<{ manage: [] }>();
const props = defineProps<{ session: string; visible: boolean }>();
const INTERVAL = 3000;
const HISTORY = 30;
const id = useId();
type Reading = number | undefined;
type Point = {
  cpu: Reading;
  memory: Reading;
  disk: Reading;
  rx: Reading;
  tx: Reading;
};
type Counters = {
  total: number;
  idle: number;
  rx: number;
  tx: number;
  at: number;
};
const load = ref(""),
  mounts = ref<string[][]>([]),
  devices = ref<string[][]>([]),
  storage = ref(false);
let sectors = new Map<string, number[]>();
const history = ref<Point[]>([]);
const memory = ref(""),
  disk = ref("");
const rows = ref<string[][]>([]);
const error = ref(""),
  busy = ref(false),
  time = ref("");
let previous: Counters | undefined;
let timer: ReturnType<typeof setTimeout> | undefined;
let revision = 0;

function ratio(used: number, total: number): Reading {
  if (
    !Number.isFinite(used) ||
    !Number.isFinite(total) ||
    total <= 0 ||
    used < 0 ||
    used > total
  )
    return;
  return Math.round((1000 * used) / total) / 10;
}
function format(n: number) {
  return String(Number(n.toFixed(n < 10 ? 2 : 1)));
}
// /proc/meminfo 和 df -Pk 都按 KiB 返回，两端容量使用相同单位。
function capacity(used: number, total: number) {
  if (ratio(used, total) === undefined) return "容量不可用";
  const level = Math.min(3, Math.floor(Math.log(total) / Math.log(1024)));
  const scale = 1024 ** level;
  return (
    format(used / scale) +
    " / " +
    format(total / scale) +
    " " +
    ["KiB", "MiB", "GiB", "TiB"][level]
  );
}
function speed(bytes: Reading) {
  if (bytes === undefined) return history.value.length < 2 ? "采样中" : "—";
  const level =
    bytes < 1024
      ? 0
      : Math.min(3, Math.floor(Math.log(bytes) / Math.log(1024)));
  return (
    format(bytes / 1024 ** level) +
    " " +
    ["B/s", "KiB/s", "MiB/s", "GiB/s"][level]
  );
}
function consume(text: string) {
  const lines = text.trim().split("\n");
  const sample = (key: string) =>
    lines
      .find((line) => line.startsWith(key + " "))
      ?.trim()
      .split(/\s+/)
      .slice(1)
      .map(Number) ?? [];
  const [total, idle] = sample("cpu"),
    [ram, available] = sample("mem"),
    [size, used] = sample("disk"),
    [rx, tx] = sample("net");
  const at = performance.now();
  // CPU 和流量必须通过两次有效的累计值计算，断点、计数器回退均不补零。
  const prev = previous;
  const rate = (value: number, key: "rx" | "tx"): Reading => {
    if (!prev || at <= prev.at || value < prev[key]) return;
    const bytes = ((value - prev[key]) * 1000) / (at - prev.at);
    return Number.isFinite(bytes) ? bytes : undefined;
  };
  const cpu =
    prev && idle >= prev.idle
      ? ratio(total - prev.total - (idle - prev.idle), total - prev.total)
      : undefined;
  memory.value = capacity(ram - available, ram);
  disk.value = capacity(used, size);
  history.value = [
    ...history.value.slice(1 - HISTORY),
    {
      cpu,
      memory: ratio(ram - available, ram),
      disk: ratio(used, size),
      rx: rate(rx, "rx"),
      tx: rate(tx, "tx"),
    },
  ];
  load.value = sample("load").join(" / ");
  mounts.value = lines
    .filter((l) => l.startsWith("mount "))
    .map((l) => l.split(" ").slice(1));
  const next = new Map<string, number[]>();
  devices.value = lines
    .filter((l) => l.startsWith("io "))
    .map((l) => {
      const [, name, read, write] = l.split(" ");
      next.set(name, [+read, +write]);
      const last = sectors.get(name);
      const throughput = (n: number, i: number) =>
        prev && last && n >= last[i] && at > prev.at
          ? speed(((n - last[i]) * 512000) / (at - prev.at))
          : "—";
      return [name, throughput(+read, 0), throughput(+write, 1)];
    });
  sectors = next;
  previous = { total, idle, rx, tx, at };
  rows.value = lines
    .map((line) => line.trim().match(/^(\d+)\s+([\d.-]+)\s+([\d.-]+)\s+(.+)$/))
    .filter((match): match is RegExpMatchArray => !!match)
    .map((match) => {
      const extra = match[4].match(/^(\S+)\s+(\d+)\s+(\S+)\s+(.+)$/);
      return extra
        ? [
            ...match.slice(1, 4),
            extra[4],
            extra[1],
            format(+extra[2] / 1024) + " MiB",
            extra[3],
          ]
        : match.slice(1);
    });
  time.value = new Date().toLocaleTimeString("zh-CN", { hour12: false });
}

const latest = computed(() => history.value.at(-1));
// 百分比固定 0–100，收发共用同一速率轴。缺失样本分段绘制，避免画出虚构的连续趋势。
function plot(key: keyof Point, max: number) {
  let line = "",
    area = "",
    start = "",
    last = "";
  function close() {
    if (start) area += " L " + last + " 34 H " + start + " Z ";
    start = "";
  }
  history.value.forEach((point, index) => {
    const value = point[key];
    if (value === undefined) return close();
    const x = (
      1 +
      (index * 98) / Math.max(1, history.value.length - 1)
    ).toFixed(2);
    const y = (34 - (value * 32) / max).toFixed(2);
    const step = (start ? " L " : " M ") + x + " " + y;
    line += step + (start ? "" : " h 0.01");
    area += step;
    start ||= x;
    last = x;
  });
  close();
  return { line, area };
}
const metrics = computed(() => {
  const cpu = latest.value?.cpu;
  const definitions = [
    {
      key: "cpu",
      label: "CPU",
      icon: Cpu,
      detail:
        cpu === undefined
          ? "使用率"
          : "空闲 " + (1000 - Math.round(cpu * 10)) / 10 + "%",
    },
    { key: "memory", label: "内存", icon: MemoryStick, detail: memory.value },
    { key: "disk", label: "磁盘 /", icon: HardDrive, detail: disk.value },
  ] as const;
  return definitions.map((item) => {
    const current = latest.value?.[item.key];
    const waiting =
      !time.value || (item.key === "cpu" && history.value.length < 2);
    return {
      ...item,
      ...plot(item.key, 100),
      value:
        current === undefined ? (waiting ? "采样中" : "不可用") : current + "%",
    };
  });
});
const network = computed(() => {
  const max = Math.max(
    1,
    ...history.value.flatMap((p) => [p.rx ?? 0, p.tx ?? 0]),
  );
  return [
    {
      key: "rx",
      label: "接收",
      icon: ArrowDown,
      rate: speed(latest.value?.rx),
      ...plot("rx", max),
    },
    {
      key: "tx",
      label: "发送",
      icon: ArrowUp,
      rate: speed(latest.value?.tx),
      ...plot("tx", max),
    },
  ];
});
const percent = (value: string) => (value === "-" ? "—" : value + "%");

async function refresh() {
  clearTimeout(timer);
  if (!props.visible || !props.session || busy.value) return;
  const current = revision;
  busy.value = true;
  error.value = "";
  try {
    const text = await api<string>("ssh_monitor", { session: props.session });
    if (revision === current) consume(text);
  } catch (e) {
    if (revision === current) {
      previous = undefined;
      error.value = String(e);
    }
  } finally {
    if (revision === current) {
      busy.value = false;
      if (props.visible && !error.value) timer = setTimeout(refresh, INTERVAL);
    }
  }
}
function stop() {
  revision++;
  clearTimeout(timer);
  previous = undefined;
  busy.value = false;
}
watch(
  [() => props.session, () => props.visible],
  () => {
    stop();
    load.value = "";
    mounts.value = [];
    devices.value = [];
    sectors.clear();
    history.value = [];
    rows.value = [];
    disk.value = memory.value = time.value = error.value = "";
    if (props.visible) void refresh();
  },
  { immediate: true },
);
onBeforeUnmount(stop);
</script>

<template>
  <div class="monitor">
    <header class="op-line">
      <Server />
      <b>Linux 主机</b
      ><button :class="{ chosen: !storage }" @click="storage = false">
        进程</button
      ><button :class="{ chosen: storage }" @click="storage = true">
        磁盘 I/O
      </button>
      <button @click="$emit('manage')">进程管理</button>
      <small v-if="load" title="最近 1、5、15 分钟">负载 {{ load }}</small>
      <span class="spacer" />
      <small v-if="error" role="alert" :title="error">{{ error }}</small>
      <small v-else class="sampling"
        >每 3 秒采样 · {{ time || "读取中" }}</small
      >
      <button
        type="button"
        title="刷新监控"
        aria-label="刷新监控"
        :disabled="busy"
        @click="refresh"
      >
        <RefreshCw />
      </button>
    </header>
    <div v-if="!error || time" class="metrics">
      <section
        v-for="item in metrics"
        :key="item.key"
        :class="item.key"
        :aria-label="item.label + '使用率'"
      >
        <div class="label"><component :is="item.icon" />{{ item.label }}</div>
        <strong>{{ item.value }}</strong>
        <small :title="item.detail">{{ item.detail }}</small>
        <svg viewBox="0 0 100 36" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient :id="id + item.key" x2="0" y2="100%">
              <stop offset="0" stop-color="currentColor" stop-opacity=".24" />
              <stop offset="1" stop-color="currentColor" stop-opacity=".02" />
            </linearGradient>
          </defs>
          <path
            v-if="item.area"
            :d="item.area"
            :fill="'url(#' + id + item.key + ')'"
          />
          <path
            v-if="item.line"
            class="curve"
            :d="item.line"
            vector-effect="non-scaling-stroke"
          />
        </svg>
      </section>
      <section class="network" aria-label="网络速率">
        <div class="label"><Network />网络</div>
        <span
          v-for="series in network"
          :key="series.key"
          :class="series.key"
          :title="series.label + ' ' + series.rate"
        >
          <component :is="series.icon" /><span>{{ series.label }}</span
          >{{ series.rate }}
        </span>
        <svg viewBox="0 0 100 36" preserveAspectRatio="none" aria-hidden="true">
          <path
            v-for="series in network"
            :key="series.key"
            class="curve"
            :class="series.key"
            :d="series.line"
            vector-effect="non-scaling-stroke"
          />
        </svg>
      </section>
    </div>
    <div v-if="time" class="processes">
      <template v-if="storage"
        ><table>
          <thead>
            <tr>
              <th>设备</th>
              <th>读取</th>
              <th>写入</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="d in devices" :key="d[0]">
              <td v-for="(v, i) in d" :key="i">{{ v }}</td>
            </tr>
          </tbody>
        </table>
        <p v-if="!devices.length">未获取块设备统计</p>
        <table>
          <thead>
            <tr>
              <th>挂载点</th>
              <th>已用 / 总量</th>
              <th>使用率</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="m in mounts" :key="m[2]">
              <td>{{ m[2] }}</td>
              <td>{{ capacity(+m[1], +m[0]) }}</td>
              <td>{{ ratio(+m[1], +m[0]) ?? "—" }}%</td>
            </tr>
          </tbody>
        </table>
        <p v-if="!mounts.length">未获取设备挂载信息</p></template
      >
      <table v-else aria-label="主机进程">
        <thead>
          <tr>
            <th scope="col">进程名称</th>
            <th scope="col">PID</th>
            <th scope="col">CPU</th>
            <th scope="col">内存</th>
            <th>状态</th>
            <th>驻留内存</th>
            <th>运行时长</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in rows" :key="row[0]">
            <td :title="row[3]">{{ row[3] }}</td>
            <td>{{ row[0] }}</td>
            <td>{{ percent(row[1]) }}</td>
            <td>{{ percent(row[2]) }}</td>
            <td>{{ row[4] || "—" }}</td>
            <td>{{ row[5] || "—" }}</td>
            <td>{{ row[6] || "—" }}</td>
          </tr>
        </tbody>
      </table>
      <p v-if="!rows.length">未取得进程列表，请检查 ps 是否支持按 CPU 排序。</p>
    </div>
  </div>
</template>

<style scoped>
.monitor {
  --edge: 1px;
  --gutter: var(--pad);
  --spacing: var(--gap);
  --metric-height: calc(var(--row) * 3);
  container: monitor / size;
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: auto;
  font-variant-numeric: tabular-nums;
  background: var(--bg);
}
header {
  flex: none;
  min-height: calc(var(--row) + var(--sm));
  padding-inline: var(--gutter) var(--spacing);
  color: var(--ink);
}
header svg {
  color: var(--secondary);
}
header button {
  height: var(--op-size);
  padding-inline: var(--sm);
}
header small {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
header small[role="alert"] {
  color: var(--red);
}
.sampling {
  display: inline-flex;
  align-items: center;
  gap: var(--spacing);
}
.sampling::before {
  content: "";
  width: var(--tree-gap);
  height: var(--tree-gap);
  border-radius: 50%;
  background: var(--green);
}
.metrics {
  flex: none;
  margin-inline: var(--gutter);
  margin-bottom: var(--spacing);
  display: grid;
  gap: var(--spacing);
  grid-template-columns: repeat(3, minmax(0, 1fr)) minmax(0, 1.27fr);
}
.metrics section {
  --tone: var(--accent);
  display: grid;
  grid-template-columns: minmax(0, max-content) minmax(0, 1fr);
  grid-template-rows: auto 1fr auto;
  align-items: center;
  column-gap: var(--spacing);
  min-width: 0;
  height: var(--metric-height);
  padding: var(--spacing) var(--gutter);
  background: var(--top);
  border: var(--edge) solid var(--grid);
  border-radius: var(--radius);
}
.metrics .memory {
  --tone: var(--green);
}
.metrics .disk {
  --tone: var(--amber);
}
.metrics .label,
.network > span {
  grid-column: 1;
  display: flex;
  gap: var(--sm);
  align-items: center;
  white-space: nowrap;
  font-size: var(--small);
  color: var(--text);
  font-weight: 550;
}
.metrics .label svg,
.network > span svg {
  --icon: calc(var(--lg) - 2 * var(--edge));
  color: var(--tone);
}
.metrics strong {
  grid-column: 1;
  font-size: var(--xl);
  font-weight: 620;
  line-height: 1.25;
}
.metrics small {
  grid-column: 1;
  white-space: nowrap;
}
.metrics section > svg {
  grid-column: 2;
  grid-row: 1 / -1;
  width: 100%;
  height: 74%;
  color: var(--tone);
  background: repeating-linear-gradient(
    to top,
    var(--line) 0,
    var(--line) var(--edge),
    transparent var(--edge),
    transparent 48%
  );
}
.curve {
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.network > span {
  align-self: end;
  color: var(--ink);
}
.network .rx {
  --tone: var(--accent);
  color: var(--accent);
}
.network .tx {
  --tone: var(--green);
  color: var(--green);
}
.network > span span {
  font-weight: 400;
  color: var(--secondary);
}
.network > span.rx {
  align-self: center;
}
.processes {
  flex: 1;
  min-height: calc(var(--row) * 2);
  overflow: auto;
  overscroll-behavior: contain;
}
table {
  min-width: calc(var(--op-input) * 3);
  width: 100%;
  border-spacing: 0;
  border-collapse: separate;
  table-layout: fixed;
}
th,
td {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  height: var(--row);
  padding-inline: var(--gutter);
  text-align: right;
  border-bottom: var(--edge) solid var(--grid);
}
th {
  background: var(--wash);
  color: var(--secondary);
  font-weight: 550;
  font-size: var(--small);
  position: sticky;
  z-index: 1;
  top: 0;
}
th:first-child,
td:first-child {
  text-align: left;
  width: 27%;
}
td:first-child {
  font-family: var(--mono);
  font-size: var(--small);
}
td:not(:first-child) {
  color: var(--text);
}
tbody tr:hover {
  background: var(--hover);
}
.processes p {
  color: var(--secondary);
  margin: var(--pad);
}
@container monitor (max-height: 285px) {
  .metrics {
    --metric-height: calc(var(--row) * 2 + var(--lg));
  }
  header,
  th,
  td {
    min-height: var(--foot);
    height: var(--foot);
  }
}
@container monitor (max-width: 880px) {
  .metrics {
    --gutter: var(--gap);
    --spacing: var(--tree-gap);
  }
  .network > span span {
    display: none;
  }
  .metrics section:not(.network) > svg {
    grid-row: 1 / 3;
  }
  .metrics small {
    grid-column: 1 / -1;
  }
}
@container monitor (max-height: 220px) {
  .metrics {
    --metric-height: calc(var(--row) * 2 + var(--tree-gap));
    --spacing: var(--sm);
  }
  .metrics strong {
    font-size: var(--lg);
  }
  .processes th,
  .processes td {
    height: var(--op-size);
  }
}
@container monitor (max-width: 600px) {
  .metrics {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .network > span span {
    display: inline;
  }
}
</style>
