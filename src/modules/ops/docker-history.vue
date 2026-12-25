<script setup lang="ts">
import { onMounted, ref } from "vue";
import { History, RefreshCw } from "lucide-vue-next";
import { request, scrub } from "./docker-client";
export interface ReleaseRecord {
  id: string;
  time: string;
  name: string;
  before: string;
  after: string;
  beforeId: string;
  afterId: string;
  rollback: boolean;
  status: number;
  created?: string;
  container: string;
}
const props = defineProps<{ assetId: string }>();
defineEmits<{ rollback: [row: ReleaseRecord] }>();
const rows = ref<ReleaseRecord[]>([]),
  page = ref(0),
  more = ref(false),
  busy = ref(false),
  error = ref("");
const outcomes = ["结果待核实", "已完成", "失败或结果未确认", "已自动恢复"];
async function load(index: number) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    const result = await request<{ rows: ReleaseRecord[]; more: boolean }>(
      props.assetId,
      "releaseHistory",
      "",
      { page: index },
    );
    rows.value = result.rows;
    more.value = result.more;
    page.value = index;
  } catch (e) {
    error.value = scrub(String(e));
  } finally {
    busy.value = false;
  }
}
onMounted(() => load(0));
</script>
<template>
  <section class="container-detail">
    <header class="op-line">
      <h2>发布记录</h2>
      <span class="spacer" /><button :disabled="busy" @click="load(0)">
        <RefreshCw :class="{ 'op-loader': busy }" />刷新记录
      </button>
    </header>
    <p>
      仅显示本机通过「更新与回滚」提交的操作。回滚前会重新检查当前容器和上一版本。
    </p>
    <p v-if="error" role="alert" class="failure">{{ error }}</p>
    <table v-if="rows.length">
      <thead>
        <tr>
          <th>时间 / 操作</th>
          <th>容器</th>
          <th>原版本</th>
          <th>目标版本</th>
          <th>结果</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="r in rows" :key="r.id">
          <td>
            {{ new Date(r.time).toLocaleString("zh-CN", { hour12: false })
            }}<small>{{ r.rollback ? "回滚" : "更新" }}</small>
          </td>
          <td>
            {{ scrub(r.name) }}<small>{{ r.container.slice(0, 12) }}</small>
          </td>
          <td>
            {{ scrub(r.before) }}<small>{{ r.beforeId.slice(7, 19) }}</small>
          </td>
          <td>
            {{ scrub(r.after) }}<small>{{ r.afterId.slice(7, 19) }}</small>
          </td>
          <td :class="{ done: r.status === 1 }">{{ outcomes[r.status] }}</td>
          <td>
            <button
              v-if="r.status === 1 && r.created"
              :disabled="busy"
              @click="$emit('rollback', r)"
            >
              <History />检查回滚
            </button>
          </td>
        </tr>
      </tbody>
    </table>
    <p v-else-if="!error" role="status">
      {{ busy ? "正在读取发布记录…" : "当前引擎暂无发布记录" }}
    </p>
    <div v-if="more || page" class="op-line">
      <button :disabled="busy || !page" @click="load(page - 1)">上一页</button
      >第 {{ page + 1 }} 页<button
        :disabled="busy || !more"
        @click="load(page + 1)"
      >
        下一页
      </button>
    </div>
  </section>
</template>
<style scoped>
table {
  width: 100%;
  border-collapse: collapse;
  table-layout: fixed;
  text-align: left;
}
th,
td {
  padding: var(--gap);
  border-bottom: 1px solid var(--line);
  overflow-wrap: anywhere;
}
th {
  background: var(--wash);
  position: sticky;
  top: 0;
}
small {
  display: block;
}
td:nth-child(5) {
  color: var(--amber);
}
td.done:nth-child(5) {
  color: var(--green);
}
td button {
  color: var(--accent);
}
</style>
