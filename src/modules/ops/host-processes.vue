<script setup lang="ts">
import ServiceJournal from "./service-journal.vue";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { Modal, Input as AInput, message } from "ant-design-vue";
import { api } from "../../api/client";
import { mask } from "../../api/privacy";
import { sizeLabel } from "../../stores/ssh-transfers";
const props = defineProps<{ session: string; target: string }>();
defineEmits<{ back: [] }>();
interface Process {
  key: string;
  name: string;
  pid: number;
  parent: number;
  threads: number;
  cpu: number;
  rss: number;
  user: string;
  state: string;
  started: number;
}
const columns = {
  name: "名称",
  pid: "PID",
  user: "用户",
  state: "状态",
  cpu: "平均 CPU %",
  rss: "驻留内存",
  started: "启动时间",
};
type Column = keyof typeof columns;
const sort = ref<Column>("cpu"),
  desc = ref(true),
  query = ref(""),
  busy = ref(false),
  error = ref(""),
  partial = ref(false);
const list = ref<Process[]>([]),
  chosen = ref<Process>(),
  ports = ref("");
const rows = computed(() =>
  list.value
    .filter((p) =>
      [p.name, p.pid, p.user]
        .join(" ")
        .toLowerCase()
        .includes(query.value.trim().toLowerCase()),
    )
    .sort((a, b) => {
      const x = a[sort.value],
        y = b[sort.value];
      return (
        (desc.value ? -1 : 1) *
        (typeof x === "number" ? x - Number(y) : x.localeCompare(String(y)))
      );
    }),
);
function call<T>(action: string, unit = "") {
  return api<T>("ssh_host", { session: props.session, action, unit });
}
let disposed = false,
  revision = 0;
async function refresh() {
  if (disposed || busy.value) return;
  busy.value = true;
  error.value = "";
  chosen.value = undefined;
  try {
    const data = await call<{ rows: Process[]; truncated: boolean }>(
      "processes",
    );
    list.value = data.rows;
    partial.value = data.truncated;
  } catch (e) {
    list.value = [];
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
async function detail(p: Process) {
  const seq = ++revision;
  chosen.value = p;
  ports.value = "读取中…";
  try {
    const result = await call<string[] | null>("processPorts", p.key);
    if (chosen.value === p && seq === revision)
      ports.value =
        result === null ? "ss 不可用" : result.join("、") || "无可见监听端口";
  } catch (e) {
    if (chosen.value === p && seq === revision) ports.value = String(e);
  }
}
function terminate(p: Process) {
  const session = props.session;
  Modal.confirm({
    title: "确认结束进程",
    content:
      mask(props.target + " · " + p.name) +
      " · PID " +
      p.pid +
      " · " +
      new Date(p.started * 1000).toLocaleString() +
      " 启动。发送 SIGTERM，可能中断业务。",
    okText: "继续核对",
    cancelText: "取消",
    onOk: async () => {
      if (
        disposed ||
        session !== props.session ||
        chosen.value !== p ||
        busy.value
      )
        return;
      busy.value = true;
      try {
        await call("terminate", p.key);
        message.success("已发送 SIGTERM，请刷新确认进程状态");
      } catch (e) {
        message.warning(String(e));
      } finally {
        busy.value = false;
        void refresh();
      }
    },
  });
}
onMounted(refresh);
onBeforeUnmount(() => (disposed = true));
</script>
<template>
  <section class="process-list">
    <header class="op-line">
      <button @click="$emit('back')">返回监控</button><b>进程管理</b
      ><span>{{ rows.length }} 项 {{ partial ? "· 列表已截断" : "" }}</span
      ><span class="spacer" /><a-input
        v-model:value="query"
        placeholder="名称、PID 或用户"
        allow-clear
      /><button :disabled="busy" @click="refresh">
        {{ busy ? "正在读取…" : "刷新" }}
      </button>
    </header>
    <p v-if="error" role="alert">{{ error }}</p>
    <div v-else>
      <table>
        <thead>
          <tr>
            <th v-for="(title, col) in columns" :key="col">
              <button
                @click="
                  desc = sort === col ? !desc : true;
                  sort = col;
                "
              >
                {{ title }}{{ sort === col ? (desc ? " ↓" : " ↑") : "" }}
              </button>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="p in rows"
            :key="p.key"
            :class="{ selected: p === chosen }"
            @click="detail(p)"
          >
            <td>
              <button>{{ mask(p.name) }}</button>
            </td>
            <td>{{ p.pid }}</td>
            <td>{{ mask(p.user) }}</td>
            <td>{{ p.state }}</td>
            <td>{{ p.cpu }}</td>
            <td>{{ sizeLabel(p.rss) }}</td>
            <td>{{ new Date(p.started * 1000).toLocaleString() }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <footer v-if="chosen" class="op-line">
      <b>{{ mask(chosen.name) }} · PID {{ chosen.pid }}</b
      ><span
        >父进程 {{ chosen.parent }} · {{ chosen.threads }} 线程 ·
        {{ mask(ports) }}</span
      ><ServiceJournal :session="session" :pid="String(chosen.pid)" /><span
        class="spacer"
      /><button :disabled="chosen.pid <= 1 || busy" @click="terminate(chosen)">
        结束进程
      </button>
    </footer>
  </section>
</template>
<style scoped>
.process-list {
  height: 100%;
  display: flex;
  flex-direction: column;
  font-size: var(--small);
}
header,
footer,
p {
  padding: var(--gap) var(--pad);
  white-space: nowrap;
  overflow: auto;
  flex: none;
}
header :deep(.ant-input-affix-wrapper) {
  width: var(--op-input);
}
section > div {
  overflow: auto;
  flex: 1;
}
table {
  width: 100%;
  border-spacing: 0;
  font-variant-numeric: tabular-nums;
}
td,
th {
  padding: var(--sm) var(--pad);
  text-align: right;
  border-bottom: 1px solid var(--grid);
  white-space: nowrap;
}
th {
  position: sticky;
  top: 0;
  background: var(--wash);
}
td:first-child,
th:first-child {
  text-align: left;
}
tbody tr {
  cursor: pointer;
}
tbody tr:hover,
.selected {
  background: var(--pale);
}
footer button {
  color: var(--red);
}
</style>
