<script setup lang="ts">
import { computed } from "vue";
import { Cable, FolderOpen, Network } from "lucide-vue-next";
import { mask } from "../../api/privacy";

interface Port {
  target: string;
  host?: string;
  port?: string;
  mode: "exposed" | "configured" | "published";
}
export interface Details {
  ports: Port[];
  mounts: { kind: string; source: string; target: string; writable: boolean }[];
  networks: { name: string; ipv4: string; ipv6: string; gateway: string }[];
}
const props = defineProps<{ details: Details }>();
function address(p: Port) {
  if (p.mode === "exposed") return "—";
  const host = p.host?.includes(":") ? "[" + p.host + "]" : p.host;
  return (host || "默认地址") + ":" + (p.port || "动态分配");
}
const sections = computed(() => [
  {
    title: "端口映射",
    icon: Cable,
    headers: ["宿主机", "容器端口", "发布状态"],
    rows: props.details.ports.map((p) => [
      address(p),
      p.target,
      { exposed: "未发布", configured: "仅配置", published: "已发布" }[p.mode],
    ]),
  },
  {
    title: "挂载",
    icon: FolderOpen,
    headers: ["来源", "容器路径", "类型 / 权限"],
    rows: props.details.mounts.map((m) => [
      m.source || "—",
      m.target,
      m.kind + " · " + (m.writable ? "读写" : "只读"),
    ]),
  },
  {
    title: "网络",
    icon: Network,
    headers: ["网络名称", "IP 地址", "网关"],
    rows: props.details.networks.map((n) => [
      n.name,
      [n.ipv4, n.ipv6].filter(Boolean).join(" · ") || "—",
      n.gateway || "—",
    ]),
  },
]);
</script>
<template>
  <section
    class="docker-details"
    v-for="section in sections"
    :key="section.title"
  >
    <h3 class="op-line">
      <component :is="section.icon" />{{ section.title }}
      <small>{{ section.rows.length }}</small>
    </h3>
    <table v-if="section.rows.length" :aria-label="section.title">
      <thead>
        <tr>
          <th v-for="label in section.headers" :key="label">{{ label }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="(row, i) in section.rows" :key="i">
          <td v-for="(cell, j) in row" :key="j">{{ mask(cell) }}</td>
        </tr>
      </tbody>
    </table>
    <div class="ops-note" v-else>暂无{{ section.title }}</div>
  </section>
</template>
<style scoped>
.docker-details {
  margin-bottom: var(--xl);
}
h3 {
  font-size: var(--font);
  margin: 0 0 var(--gap);
}
svg {
  color: var(--accent);
}
table {
  width: 100%;
  border-spacing: 0;
  table-layout: fixed;
  border: 1px solid var(--line);
  border-radius: var(--radius);
  overflow: hidden;
  font-size: var(--small);
}
th,
td {
  padding: var(--gap) var(--pad);
  overflow-wrap: anywhere;
  text-align: left;
}
th {
  background: var(--wash);
  color: var(--secondary);
  font-weight: 500;
}
td {
  border-top: 1px solid var(--grid);
  font-family: var(--mono);
}
</style>
