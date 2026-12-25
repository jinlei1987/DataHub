<script setup lang="ts">
import ServiceJournal from "./service-journal.vue";
import { computed, ref, onMounted, onBeforeUnmount } from "vue";
import { Input as AInput, Modal, message } from "ant-design-vue";
import { RefreshCw } from "lucide-vue-next";
import { api } from "../../api/client";
import { mask } from "../../api/privacy";
const props = defineProps<{ session: string; target: string }>();
const mode = ref("services"),
  filter = ref(""),
  busy = ref(false),
  error = ref(""),
  output = ref(""),
  partial = ref(false);
let disposed = false;
const labels = {
  start: "启动",
  stop: "停止",
  restart: "重启",
  enable: "启用自启",
  disable: "关闭自启",
};
const rows = computed(() => {
  const items = new Map<string, string[]>();
  let files = false;
  for (const raw of output.value.split("\n")) {
    const line = raw.trim();
    if (!line) continue;
    if (line === "=files=") {
      files = true;
      continue;
    }
    const [name, b, c, d, e, ...rest] = line.split(/\s+/);
    if (mode.value === "ports") {
      if (e)
        items.set(line, [name, b, e, mask(rest.slice(1).join(" ")) || "—"]);
    } else if (name.endsWith(".service") && b) {
      const row = items.get(name) ?? [name, "—", "—", "—"];
      if (files) row[3] = b;
      else {
        row[1] = c;
        row[2] = d;
      }
      items.set(name, row);
    }
  }
  return [...items.values()].filter((row) =>
    row.join(" ").toLowerCase().includes(filter.value.trim().toLowerCase()),
  );
});
async function refresh(next = mode.value) {
  if (busy.value || disposed) return;
  if (next !== mode.value) {
    filter.value = "";
    output.value = "";
    mode.value = next;
  }
  busy.value = true;
  error.value = "";
  try {
    const data = await api<{ output: string; truncated: boolean }>("ssh_host", {
      session: props.session,
      action: next,
      unit: "",
    });
    output.value = data.output;
    partial.value = data.truncated;
  } catch (e) {
    output.value = "";
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
function confirmAction(unit: string, action: keyof typeof labels) {
  const session = props.session;
  Modal.confirm({
    title: labels[action] + " · " + unit,
    content: mask(props.target) + " · 操作可能影响业务或下次启动，请核对主机。",
    okText: "继续核对",
    cancelText: "取消",
    onOk: async () => {
      if (disposed || busy.value || session !== props.session) return;
      busy.value = true;
      try {
        await api("ssh_host", { session, unit, action });
        message.success(unit + " 操作成功");
      } catch (e) {
        message.warning(String(e));
      } finally {
        busy.value = false;
        void refresh();
      }
    },
  });
}
onMounted(() => refresh());
onBeforeUnmount(() => (disposed = true));
</script>
<template>
  <section>
    <header class="op-line">
      <button
        :class="{ chosen: mode === 'services' }"
        :disabled="busy"
        @click="refresh('services')"
      >
        系统服务
      </button>
      <button
        :class="{ chosen: mode === 'ports' }"
        :disabled="busy"
        @click="refresh('ports')"
      >
        监听端口
      </button>
      <small>{{ rows.length }} 项 {{ partial ? "· 结果已截断" : "" }}</small
      ><span class="spacer" />
      <a-input
        v-model:value="filter"
        allow-clear
        placeholder="筛选服务、端口或进程"
      />
      <button title="刷新列表" :disabled="busy" @click="refresh()">
        <RefreshCw :class="{ spin: busy }" />
      </button>
    </header>
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-else-if="!rows.length">{{ busy ? "正在读取…" : "没有匹配项" }}</p>
    <div v-else>
      <table>
        <thead>
          <tr>
            <th
              v-for="label in mode === 'services'
                ? ['服务', '状态', '子状态', '开机自启', '操作']
                : ['协议', '状态', '本地地址', '进程与 PID']"
              :key="label"
            >
              {{ label }}
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in rows" :key="row.join(' ')">
            <td
              v-for="(cell, i) in row"
              :key="i"
              :class="{
                ok: cell === 'active' || cell === 'LISTEN',
                failed: cell === 'failed',
              }"
            >
              {{ mask(cell) }}
              <ServiceJournal
                v-if="mode === 'ports' && i === 3 && cell.match(/pid=(\d+)/)"
                :session="session"
                :pid="cell.match(/pid=(\d+)/)?.[1]"
              />
            </td>
            <td v-if="mode === 'services'">
              <div class="op-line">
                <ServiceJournal :session="session" :unit="row[0]" />
                <button
                  v-for="(verb, key) in labels"
                  :key="key"
                  :disabled="
                    busy ||
                    (key === 'start' && row[1] === 'active') ||
                    (key === 'stop' && row[1] === 'inactive') ||
                    (key === 'disable' && row[3] !== 'enabled') ||
                    (key === 'enable' && row[3] !== 'disabled')
                  "
                  @click="confirmAction(row[0], key)"
                >
                  {{ verb }}
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
<style scoped>
section {
  height: 100%;
  display: flex;
  flex-direction: column;
  min-width: 0;
}
header,
p {
  padding: var(--gap) var(--pad);
  white-space: nowrap;
}
header :deep(.ant-input-affix-wrapper) {
  width: var(--op-input);
}
section > div {
  overflow: auto;
  flex: 1;
}
th,
td {
  white-space: nowrap;
  text-align: left;
  padding: var(--sm) var(--pad);
  height: var(--row);
  border-bottom: 1px solid var(--grid);
}
th {
  position: sticky;
  top: 0;
  background: var(--wash);
  color: var(--secondary);
}
table {
  width: 100%;
  border-spacing: 0;
  font-size: var(--small);
}
td:first-child {
  font-family: var(--mono);
}
td button {
  color: var(--accent);
}
.ok {
  color: var(--green);
}
.failed {
  color: var(--red);
}
</style>
