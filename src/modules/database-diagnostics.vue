<script setup lang="ts">
import { ref, computed, watch, onBeforeUnmount } from "vue";
import {
  Drawer as ADrawer,
  Input as AInput,
  Spin as ASpin,
} from "ant-design-vue";
import { Activity, RefreshCw } from "lucide-vue-next";
import { api, names } from "../api/client";
import { mask } from "../api/privacy";
import { useWorkspace } from "../stores/workspace";
const props = defineProps<{ statement: () => string }>();
const ws = useWorkspace();
const mysql = computed(() => ws.current.profile.kind === "mysql");
const open = ref(false),
  busy = ref(false),
  error = ref(""),
  search = ref(""),
  time = ref(""),
  auto = ref(false);
const modes = {
  sessions: "会话",
  locks: "锁等待",
  slow: "慢查询",
  estimate: "执行计划",
};
type Mode = keyof typeof modes;
const mode = ref<Mode>("sessions");
const columns = computed(
  () =>
    ({
      sessions: [
        "会话 ID",
        "库名",
        mysql.value ? "命令" : "状态",
        mysql.value ? "状态" : "等待事件",
        "状态时长 (s)",
        "语句类型",
      ],
      locks: [
        "等待会话",
        "阻塞会话",
        mysql.value ? "锁定表" : "数据库",
        mysql.value ? "等待时长 (s)" : "查询时长 (s)",
      ],
      slow: [
        "语句指纹",
        "库名",
        "次数",
        "平均 (ms)",
        "最大 (ms)",
        mysql.value ? "扫描行" : "处理行",
      ],
      estimate: ["操作", "表", "索引", "预计行数", "累计成本"],
    })[mode.value],
);
const all = ref<string[][]>([]);
const maxRows = computed(() =>
  Math.max(1, ...all.value.map((r) => Number(r[4]) || 0)),
);
const rows = computed(() =>
  all.value.filter((row) =>
    row.join(" ").toLowerCase().includes(search.value.trim().toLowerCase()),
  ),
);
let timer: ReturnType<typeof setTimeout> | undefined,
  requestId = "";
function stop() {
  clearTimeout(timer);
  if (requestId) void api("cancel", { requestId }).catch(() => {});
  requestId = "";
  busy.value = false;
}
async function load() {
  stop();
  if (!open.value) return;
  const text = mode.value === "estimate" ? props.statement() : mode.value;
  error.value = "";
  if (!text) {
    error.value = "请在查询页选中 SELECT 语句或将光标放在语句内";
    return;
  }
  const id = (requestId = crypto.randomUUID());
  busy.value = true;
  try {
    const data = await api<{ rows: string[][] }>("execute", {
      id: ws.current.id,
      requestId: id,
      action: mode.value === "estimate" ? "estimate" : "diagnostic",
      text,
    });
    if (requestId !== id) return;
    all.value = data.rows.map((r) => r.map(mask));
    time.value = new Date().toLocaleTimeString();
  } catch (e) {
    if (requestId !== id) return;
    error.value = String(e);
    all.value = [];
    if (error.value === "需要重新认证") {
      open.value = false;
      ws.login = ws.current;
    }
  } finally {
    if (requestId === id) {
      requestId = "";
      busy.value = false;
      if (auto.value && mode.value !== "estimate" && !error.value)
        timer = setTimeout(load, 5000);
    }
  }
}
function select(next: Mode) {
  mode.value = next;
  all.value = [];
  search.value = "";
  time.value = "";
  void load();
}
watch(auto, () => {
  if (auto.value) void load();
  else clearTimeout(timer);
});
watch([() => ws.current.id, () => ws.active], () => {
  open.value = false;
});
watch(
  open,
  (v) => {
    if (!v) {
      stop();
      auto.value = false;
      all.value = [];
    }
  },
  { flush: "sync" },
);
onBeforeUnmount(stop);
</script>
<template>
  <button
    @click="
      open = true;
      select('sessions');
    "
  >
    <Activity />数据库诊断
  </button>
  <a-drawer
    v-model:open="open"
    title="数据库诊断"
    width="min(94vw, var(--object-drawer))"
    destroy-on-close
  >
    <div class="diagnostic">
      <header class="op-line">
        <b
          >{{ mask(ws.current.profile.name) }} ·
          {{ names[ws.current.profile.env] }}</b
        ><span class="spacer" /><small>{{ time }}</small>
        <label v-if="mode !== 'estimate'"
          ><input type="checkbox" v-model="auto" /> 每 5 秒刷新</label
        ><button :disabled="busy" @click="load" title="刷新诊断">
          <RefreshCw />刷新
        </button>
      </header>
      <nav class="op-line">
        <button
          v-for="(name, key) in modes"
          :key="key"
          :class="{ chosen: mode === key }"
          :disabled="key === 'estimate' && ws.tab?.view !== 'query'"
          @click="select(key)"
        >
          {{ name }}
        </button>
        <span class="spacer" /><a-input
          v-model:value="search"
          allow-clear
          placeholder="筛选当前结果"
        />
      </nav>
      <small v-if="mode === 'slow'"
        >按平均耗时排列前 100 项，统计自服务器上次重置以来的数据。{{
          mysql
            ? "依赖 performance_schema。"
            : "仅当前库，依赖 public.pg_stat_statements。"
        }}</small
      >
      <small v-else-if="mode === 'estimate'"
        >按选区或光标所在语句估算，条形表示相对预估行数。不会运行 EXPLAIN
        ANALYZE。</small
      >
      <small v-else
        >最多显示 200 项，可见范围取决于账号权限。{{
          mode === "locks" && mysql ? "仅展示 InnoDB 锁等待。" : ""
        }}</small
      >
      <p v-if="error" role="alert">{{ error }}</p>
      <a-spin v-else-if="busy && !all.length" />
      <div v-else class="grid">
        <table>
          <thead>
            <tr>
              <th v-for="c in columns" :key="c">{{ c }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="(row, n) in rows" :key="n">
              <td
                v-for="(v, i) in mode === 'estimate' ? row.slice(1) : row"
                :key="i"
                :title="v"
              >
                <template v-if="mode === 'estimate' && i === 0"
                  ><span
                    :style="{
                      paddingLeft: 'calc(var(--pad) * ' + row[0] + ')',
                    }"
                    >{{ +row[0] ? "↳ " : "" }}</span
                  ></template
                >
                <span
                  v-if="mode === 'estimate' && i === 3"
                  class="bar"
                  :style="{ width: ((Number(v) || 0) * 100) / maxRows + '%' }"
                ></span>
                <span>{{ v }}</span>
              </td>
            </tr>
          </tbody>
        </table>
        <p v-if="!rows.length">当前权限下没有匹配的记录</p>
      </div>
    </div>
  </a-drawer>
</template>
<style scoped>
.diagnostic {
  height: 100%;
  display: flex;
  flex-direction: column;
  gap: var(--pad);
}
nav :deep(.ant-input-affix-wrapper) {
  width: var(--op-input);
}
nav,
header {
  white-space: nowrap;
  flex-wrap: wrap;
}
small {
  color: var(--secondary);
}
.grid {
  overflow: auto;
  flex: 1;
}
table {
  border-spacing: 0;
  width: 100%;
  font-variant-numeric: tabular-nums;
}
td,
th {
  padding: var(--gap) var(--pad);
  white-space: nowrap;
  text-align: left;
  border-bottom: 1px solid var(--line);
  max-width: var(--op-input);
  overflow: hidden;
  text-overflow: ellipsis;
  position: relative;
}
th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--wash);
}
tr:hover {
  background: var(--hover);
}
span {
  position: relative;
}
.bar {
  position: absolute;
  background: var(--tint);
  inset: var(--sm) auto var(--sm) 0;
  border-left: solid var(--sm) var(--accent);
}
p[role="alert"] {
  color: var(--red);
}
</style>
