<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  Boxes,
  RefreshCw,
  Play,
  Square,
  RotateCw,
  ScrollText,
  Activity,
  Loader2,
  ChevronDown,
  ChevronRight,
  Copy,
  Network,
  Container as ContainerIcon,
  ListFilter,
} from "lucide-vue-next";
import { api } from "../../api/client";
import { mask } from "../../api/privacy";
import { copyText } from "../../api/clipboard";
import { useOps, type Asset } from "../../stores/ops";
import DockerDetails, { type Details } from "./docker-details.vue";
import DockerLogs from "./docker-logs.vue";

interface Container {
  id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  compose: string;
}
interface Stats {
  CPUPerc: string;
  MemUsage: string;
  NetIO: string;
  BlockIO: string;
}
const controls = [
  { action: "start", label: "启动", icon: Play, states: ["exited", "created"] },
  { action: "stop", label: "停止", icon: Square, states: ["running"] },
  { action: "restart", label: "重启", icon: RotateCw, states: ["running"] },
] as const;
const views = [
  { action: "details", label: "容器详情", icon: Network },
  { action: "stats", label: "资源用量", icon: Activity },
  { action: "logs", label: "最近 200 行日志", icon: ScrollText },
] as const;
type Panel = (typeof views)[number]["action"];
type Read = Panel | "list";
type Action = Read | (typeof controls)[number]["action"];
const props = defineProps<{ asset: Asset }>();
const hub = useOps();
const containers = ref<Container[]>([]),
  selected = ref(""),
  pending = ref<Action>(),
  error = ref(""),
  retry = ref<Read>(),
  loaded = ref(false),
  search = ref(""),
  filter = ref(""),
  folded = ref(new Set<string>()),
  searchFolds = ref(new Set<string>());
const logs = ref<string>(),
  stats = ref<Stats>(),
  details = ref<Details>(),
  panel = ref<Panel>(),
  info = ref("");
const busy = computed(() => !!pending.value);
const stateNames = new Map(
  Object.entries({
    running: "运行中",
    exited: "已退出",
    created: "已创建",
    paused: "已暂停",
    restarting: "重启中",
    removing: "移除中",
    dead: "异常",
  }),
);
const states = computed(() => [
  ...new Set(containers.value.map((c) => c.state)),
]);
const current = computed(() =>
  containers.value.find((c) => c.id === selected.value),
);
const query = computed(() => search.value.trim().toLowerCase());
const collapsed = computed(() =>
  query.value || filter.value ? searchFolds.value : folded.value,
);
watch([query, filter], () => searchFolds.value.clear());
function toggle(key: string) {
  const set = collapsed.value;
  if (set.has(key)) set.delete(key);
  else set.add(key);
}
const groups = computed(() => {
  const map = new Map<string, Container[]>();
  for (const c of containers.value) {
    if (filter.value && filter.value !== c.state) continue;
    if (
      ![c.name, c.image, c.compose, c.id].some((s) =>
        s.toLowerCase().includes(query.value),
      )
    )
      continue;
    const key = c.compose || "独立容器";
    if (!map.has(key)) map.set(key, []);
    map.get(key)!.push(c);
  }
  return [...map.entries()];
});
const matchesSelection = computed(() =>
  groups.value.some(([, rows]) => rows.some((c) => c.id === selected.value)),
);
function clearPanel() {
  panel.value = undefined;
  logs.value = undefined;
  stats.value = undefined;
  details.value = undefined;
}
function select(id: string) {
  if (id === selected.value) return;
  selected.value = id;
  clearPanel();
  error.value = info.value = "";
  retry.value = undefined;
}
function call<T>(action: Action, container = "") {
  return api<T>("docker_request", { id: props.asset.id, action, container });
}
function scrub(text: string) {
  return mask(
    text
      .replace(/\x1b\[[0-9;]*m/g, "")
      .replace(/(authorization["']?\s*[:=]\s*|bearer\s+).*/gi, "$1******")
      .replace(
        /((?:password|passwd|secret|token|api[_-]?key|access[_-]?key|密钥|密码)["']?\s*[:=]\s*).*/gi,
        "$1******",
      )
      .replace(/(\w+:\/\/)[^\s/@]+:[^\s/@]+@/g, "$1******@"),
  );
}
async function run(action: Action) {
  if (busy.value) return;
  const id = selected.value;
  const change = controls.find((c) => c.action === action);
  if (action !== "list" && (!current.value || !matchesSelection.value)) return;
  pending.value = action;
  error.value = info.value = "";
  retry.value = undefined;
  try {
    if (action === "logs" || action === "stats" || action === "details") {
      panel.value = action;
      retry.value = action;
      if (action === "logs")
        logs.value = scrub((await call<{ logs: string }>(action, id)).logs);
      else if (action === "stats") stats.value = await call<Stats>(action, id);
      else details.value = await call<Details>(action, id);
      return;
    }
    if (change) {
      if ((await call<{ cancelled?: boolean }>(action, id)).cancelled) return;
      info.value = change.label + "操作已执行";
      clearPanel();
    }
    // 即使变更成功后刷新失败，也只能重新加载列表，不能重放启停命令。
    pending.value = retry.value = "list";
    const before = current.value;
    const { containers: rows } = await call<{ containers: Container[] }>(
      "list",
    );
    containers.value = rows;
    loaded.value = true;
    if (!states.value.includes(filter.value)) filter.value = "";
    if (!current.value) select(rows[0]?.id || "");
    else if (before?.state !== current.value.state) clearPanel();
  } catch (e) {
    error.value = scrub(String(e));
    if (!retry.value) retry.value = "list";
  } finally {
    pending.value = undefined;
  }
}
const progress = computed(() => {
  switch (pending.value) {
    case "list":
      return loaded.value ? "正在刷新容器" : "正在连接 Docker 并读取容器";
    case "logs":
      return "正在读取最近 200 行日志";
    case "details":
      return "正在读取端口、挂载和网络";
    case "stats":
      return "正在采集资源用量";
    default:
      return pending.value
        ? "正在处理" +
            controls.find((c) => c.action === pending.value)?.label +
            "请求"
        : "";
  }
});
</script>

<template>
  <div class="op-line op-head docker-head">
    <Boxes /><b>{{ mask(hub.describe(asset)) }}</b>
    <small v-if="loaded">{{ containers.length }} 个容器</small>
    <div class="spacer" />
    <input
      class="op-text"
      type="search"
      v-model="search"
      aria-label="筛选容器"
      placeholder="筛选 Compose、容器或镜像"
    />
    <button class="play" @click="run('list')" :disabled="busy">
      <RefreshCw :class="{ 'op-loader': pending === 'list' }" />{{
        pending === "list"
          ? loaded
            ? "刷新中"
            : "连接中"
          : loaded
            ? "刷新"
            : "加载容器"
      }}
    </button>
    <div v-if="busy" class="op-progress" aria-hidden="true"></div>
  </div>
  <div v-if="error" class="ops-note failure op-line" role="alert">
    <span class="op-grow">{{ error }}</span>
    <button
      v-if="retry && (retry === 'list' || matchesSelection)"
      @click="run(retry)"
    >
      <RefreshCw />{{ retry === "list" && loaded ? "重新加载" : "重试" }}
    </button>
  </div>
  <div v-if="!loaded && !busy" class="ops-empty">
    <Boxes />
    <h2>{{ mask(asset.name) }}</h2>
    <p>点击「加载容器」连接引擎并读取容器列表。详情、日志和用量按需获取。</p>
  </div>
  <div v-else-if="!loaded" class="docker-layout docker-loading">
    <div class="docker-list" aria-hidden="true">
      <i v-for="n in 7" :key="n" class="op-skeleton" />
    </div>
    <div class="container-detail">
      <div class="op-line" role="status">
        <Loader2 class="op-loader" />{{ progress }}
      </div>
      <i v-for="n in 4" :key="n" class="op-skeleton" aria-hidden="true" />
    </div>
  </div>
  <div v-else class="docker-layout" :aria-busy="busy">
    <div class="docker-list">
      <label class="op-line docker-filter"
        ><ListFilter />
        <select v-model="filter" aria-label="容器状态">
          <option value="">全部状态</option>
          <option v-for="state in states" :key="state" :value="state">
            {{ stateNames.get(state) || state }}
          </option>
        </select>
      </label>
      <section v-for="[group, items] in groups" :key="group">
        <button
          class="compose-toggle"
          :aria-expanded="!collapsed.has(group)"
          @click="toggle(group)"
        >
          <component
            :is="collapsed.has(group) ? ChevronRight : ChevronDown"
            class="arrow"
          />
          <span>{{ mask(group) }}</span><small>{{ items.length }}</small>
        </button>
        <template v-if="!collapsed.has(group)">
          <button
            v-for="c in items"
            :key="c.id"
            :disabled="busy"
            :class="{ chosen: selected === c.id }"
            :title="mask(c.name)"
            @click="select(c.id)"
          >
            <i :class="{ running: c.state === 'running' }" /><span>{{
              mask(c.name)
            }}</span
            ><small>{{ stateNames.get(c.state) || c.state }}</small>
          </button>
        </template>
      </section>
      <p v-if="!groups.length" class="ops-note">
        {{ containers.length ? "暂无匹配的容器" : "当前引擎没有容器" }}
      </p>
    </div>
    <div v-if="current && matchesSelection" class="container-detail">
      <div class="op-line docker-title">
        <ContainerIcon />
        <h2>{{ mask(current.name) }}</h2>
        <button
          title="复制容器名"
          aria-label="复制容器名"
          @click="copyText(mask(current.name))"
        >
          <Copy />
        </button>
        <small :class="{ healthy: current.state === 'running' }">{{
          stateNames.get(current.state) || current.state
        }}</small>
      </div>
      <p>
        {{ mask(current.image) }} · {{ mask(current.compose || "独立容器") }}
      </p>
      <div class="op-line docker-controls">
        <code>{{ current.id.slice(0, 12) }}</code>
        <button
          title="复制完整容器 ID"
          aria-label="复制完整容器 ID"
          @click="copyText(current.id)"
        >
          <Copy />
        </button>
        <small>{{ mask(current.status) }}</small>
        <div class="op-line docker-lifecycle">
          <button
            v-for="cmd in controls"
            :key="cmd.action"
            class="op-stroke"
            @click="run(cmd.action)"
            :disabled="
              busy || !cmd.states.some((state) => state === current?.state)
            "
          >
            <Loader2
              v-if="pending === cmd.action"
              class="op-loader"
            /><component v-else :is="cmd.icon" />{{ cmd.label }}
          </button>
        </div>
      </div>
      <div class="op-ok" v-if="info">{{ info }}</div>
      <div class="op-line detail-actions">
        <button
          v-for="view in views"
          :key="view.action"
          @click="run(view.action)"
          :aria-pressed="panel === view.action"
          :disabled="
            busy || (view.action === 'stats' && current.state !== 'running')
          "
        >
          <Loader2 v-if="pending === view.action" class="op-loader" /><component
            v-else
            :is="view.icon"
          />{{ view.label }}
        </button>
      </div>
      <div v-if="busy" class="op-line docker-progress" role="status">
        {{ progress }}
      </div>
      <DockerDetails v-if="panel === 'details' && details" :details="details" />
      <div v-else-if="panel === 'stats' && stats" class="stat-strip">
        <span
          v-for="[label, value] in [
            ['CPU', stats.CPUPerc],
            ['内存', stats.MemUsage],
            ['网络', stats.NetIO],
            ['磁盘读写', stats.BlockIO],
          ]"
          :key="label"
          >{{ label }} <b>{{ value || "—" }}</b></span
        >
      </div>
      <DockerLogs
        v-else-if="panel === 'logs' && logs !== undefined"
        :logs="logs"
        :busy="busy"
        @refresh="run('logs')"
      />
      <button
        v-else-if="!panel && !busy"
        class="docker-explore"
        :disabled="busy"
        @click="run('details')"
      >
        <Network /> 查看端口映射、挂载和网络 <ChevronRight />
      </button>
    </div>
    <div v-else class="ops-empty">
      <ContainerIcon />
      <p>
        {{
          groups.length
            ? "从左侧选择容器查看详情"
            : containers.length
              ? "请调整筛选条件"
              : "该引擎下暂无容器"
        }}
      </p>
    </div>
  </div>
</template>
