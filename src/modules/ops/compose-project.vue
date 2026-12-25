<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { Modal as AModal, Button as AButton } from "ant-design-vue";
import { ArrowRight, ArrowUpRight, RefreshCw, Boxes } from "lucide-vue-next";
import { request, scrub } from "./docker-client";
import { alerting, status, type Observation } from "./docker-observation";
const props = defineProps<{ assetId: string; project: string }>();
defineEmits<{ close: []; open: [id: string] }>();
const rows = ref<Observation[]>([]),
  key = ref(""),
  loading = ref(false),
  error = ref("");
const services = computed(() => {
  const map = new Map<string, Observation[]>();
  for (const row of rows.value) {
    if (!row.service) continue;
    if (!map.has(row.service)) map.set(row.service, []);
    map.get(row.service)!.push(row);
  }
  return [...map]
    .map(([name, members]) => ({
      name,
      members,
      live: members.filter((m) => m.state === "running").length,
      deps: [
        ...new Map(
          members.flatMap((m) => m.depends).map((d) => [d.name, d]),
        ).values(),
      ],
    }))
    .sort(
      (a, b) => b.deps.length - a.deps.length || a.name.localeCompare(b.name),
    );
});
const active = computed(
  () => services.value.find((s) => s.name === key.value) || services.value[0],
);
const dependants = computed(() =>
  services.value.filter((s) =>
    s.deps.some((d) => d.name === active.value?.name),
  ),
);
async function refresh() {
  if (loading.value) return;
  error.value = "";
  loading.value = true;
  try {
    rows.value = (
      await request<{ rows: Observation[] }>(
        props.assetId,
        "composeOverview",
        "",
        { project: props.project },
      )
    ).rows;
  } catch (e) {
    error.value = scrub(String(e));
    rows.value = [];
  } finally {
    loading.value = false;
  }
}
onMounted(refresh);
</script>
<template>
  <a-modal
    open
    centered
    :title="'项目详情 · ' + scrub(project)"
    :footer="null"
    width="min(94vw, 64rem)"
    @cancel="$emit('close')"
  >
    <div class="project">
      <header>
        <strong>{{ services.length }} 个服务</strong>
        <span>{{ rows.length }} 个容器</span
        ><span class="ok"
          >{{ rows.filter((r) => r.state === "running").length }} 个运行中</span
        ><span :class="{ bad: rows.some(alerting) }"
          >{{ rows.filter(alerting).length }} 个存在异常</span
        ><a-button size="small" :loading="loading" @click="refresh"
          ><RefreshCw />刷新</a-button
        >
      </header>
      <p v-if="error" role="alert" class="bad">{{ error }}</p>
      <p v-else-if="!rows.length" role="status">
        {{ loading ? "正在读取项目服务…" : "暂无服务容器" }}
      </p>
      <template v-else>
        <div v-if="active" class="graph" aria-label="服务依赖拓扑">
          <section>
            <small>依赖当前服务</small
            ><button
              v-for="s in dependants"
              :key="s.name"
              @click="key = s.name"
            >
              {{ scrub(s.name) }}
              <small>{{ s.live }} / {{ s.members.length }}</small></button
            ><span v-if="!dependants.length">未发现</span>
          </section>
          <ArrowRight />
          <section class="focus">
            <Boxes /><strong>{{ scrub(active.name) }}</strong
            ><small
              >{{ active.live }} / {{ active.members.length }} 运行中</small
            >
          </section>
          <ArrowRight />
          <section>
            <small>当前服务依赖</small
            ><button
              v-for="d in active.deps"
              :key="d.name"
              :disabled="!services.some((s) => s.name === d.name)"
              @click="key = d.name"
            >
              {{ scrub(d.name)
              }}<small>{{
                services.some((s) => s.name === d.name)
                  ? d.condition === "依赖"
                    ? "已声明"
                    : "要求" + d.condition
                  : "未找到容器"
              }}</small></button
            ><span v-if="!active.deps.length">未记录</span>
          </section>
        </div>
        <small
          >点击服务名切换拓扑。依赖来自 Compose
          标签，仅包含已创建的服务容器，排除临时任务。</small
        >
        <div class="scroll">
          <table>
            <thead>
              <tr>
                <th>服务 / 容器</th>
                <th>镜像</th>
                <th>状态</th>
                <th>主机 → 容器端口</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="r in rows"
                :key="r.id"
                :class="{ selected: active?.name === r.service }"
              >
                <td>
                  <button v-if="r.service" @click="key = r.service">
                    {{ scrub(r.service) }}</button><span v-else>未标明服务</span
                  ><small>{{ scrub(r.name) }}</small>
                </td>
                <td>{{ scrub(r.image) }}</td>
                <td :class="{ bad: alerting(r), ok: r.state === 'running' }">
                  {{ status(r) }}
                </td>
                <td>
                  <div v-for="(p, i) in r.ports" :key="i">
                    {{
                      p.mode === "exposed"
                        ? "未发布"
                        : (p.host || "默认地址") + ":" + (p.port || "动态")
                    }}
                    → {{ p.target
                    }}{{ p.mode === "configured" ? "（仅配置）" : "" }}
                  </div>
                  {{ r.ports.length ? "" : "—" }}
                </td>
                <td>
                  <button
                    :disabled="loading"
                    :aria-label="'打开容器 ' + scrub(r.name)"
                    @click="$emit('open', r.id)"
                  >
                    打开<ArrowUpRight />
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </div>
  </a-modal>
</template>
<style scoped>
.project {
  color: var(--text);
  font-size: var(--font);
  overflow-wrap: anywhere;
}
header,
button {
  display: flex;
  align-items: center;
  gap: var(--gap);
}
header {
  margin-block: var(--pad);
  gap: var(--lg);
  flex-wrap: wrap;
}
header button {
  margin-left: auto;
}
svg {
  width: var(--lg);
  height: var(--lg);
  vertical-align: middle;
  color: var(--accent);
}
small,
.graph span {
  font-size: var(--small);
  color: var(--secondary);
  display: block;
}
.graph {
  display: grid;
  grid-template-columns: 1fr auto 1fr auto 1fr;
  gap: var(--pad);
  align-items: center;
  padding: var(--lg);
  background: var(--wash);
  border-radius: var(--radius);
  margin-bottom: var(--gap);
  max-height: 28vh;
  overflow: auto;
}
section {
  display: grid;
  gap: var(--gap);
  min-width: 0;
}
button {
  cursor: pointer;
  color: var(--accent);
  background: none;
  border: none;
  font: inherit;
  padding: 0;
}
button:disabled {
  cursor: default;
  color: var(--secondary);
}
.graph button,
.focus {
  justify-content: space-between;
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: var(--radius);
  padding: var(--gap) var(--pad);
  text-align: left;
}
.graph button:enabled:hover,
.focus {
  background: var(--tint);
  border-color: var(--accent);
}
.focus {
  justify-items: center;
  justify-content: center;
  color: var(--accent);
  padding: var(--lg);
}
.scroll {
  margin-top: var(--pad);
  overflow: auto;
  max-height: 40vh;
}
table {
  width: 100%;
  border-collapse: collapse;
  table-layout: fixed;
}
th,
td {
  text-align: left;
  padding: var(--gap);
  border-bottom: 1px solid var(--line);
}
th {
  background: var(--wash);
  position: sticky;
  top: 0;
}
th:nth-child(3) {
  width: 13%;
}
th:nth-child(4) {
  width: 28%;
}
th:last-child {
  width: 6em;
}
.selected {
  background: var(--tint);
}
.ok {
  color: var(--green);
}
.bad {
  color: var(--red);
}
</style>
