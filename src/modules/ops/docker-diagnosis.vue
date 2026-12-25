<script setup lang="ts">
import { computed } from "vue";
import { status, type Observation } from "./docker-observation";
const props = defineProps<{ data: Observation }>();
defineEmits<{ logs: []; stats: []; refresh: [] }>();
const findings = computed(() => {
  const d = props.data,
    items: { name: string; detail: string }[] = [];
  if (d.oom)
    items.push({
      name: "引擎记录了内存不足终止（OOM）",
      detail: "查看内存曲线和容器内存上限，再核对宿主机的内存压力。",
    });
  if (d.state === "restarting" || d.restarts > 0)
    items.push({
      name: d.state === "restarting" ? "容器正在重启" : "检测到历史重启",
      detail:
        "重启次数是累计值。结合启动时间和日志判断是否反复退出，核对重启策略。",
    });
  if (d.health === "unhealthy" || d.streak > 0)
    items.push({
      name: "健康检查连续失败 " + d.streak + " 次",
      detail:
        "检查探针地址、端口、超时和依赖服务状态。进程运行中仍可能无法提供服务。",
    });
  if (d.engineError)
    items.push({
      name: "引擎报告错误",
      detail:
        "核对端口冲突、挂载路径和启动权限。为避免泄露参数，未展示原始错误。",
    });
  if (["exited", "dead", "restarting"].includes(d.state)) {
    const hint: Record<number, string> = {
      0: "进程正常退出，检查该服务是否为一次性任务。",
      126: "检查启动文件权限和可执行格式。",
      127: "核对入口程序路径及镜像内的依赖。",
      137: "可能被强制终止，仅凭退出码无法确定是内存不足。",
      143: "进程可能收到终止信号，核对近期停止或部署记录。",
    };
    items.push({
      name: "退出码 " + d.exit,
      detail: hint[d.exit] || "查看退出前的日志，核对应用配置和依赖。",
    });
  }
  return items;
});
function time(t: string) {
  return !t || t.startsWith("0001-")
    ? "—"
    : new Date(t).toLocaleString("zh-CN", { hour12: false });
}
</script>
<template>
  <section aria-label="容器诊断">
    <div class="op-line">
      <h3>异常诊断</h3>
      <span>{{ status(data) }}</span><span class="spacer" /><button
        @click="$emit('refresh')"
      >
        重新诊断
      </button>
    </div>
    <dl>
      <div
        v-for="[k, v] in [
          ['累计重启', data.restarts],
          ['重启策略', data.policy || '无'],
          ['健康检查', data.health || '未配置'],
          ['启动时间', time(data.started)],
          ['结束时间', time(data.finished)],
        ]"
        :key="k"
      >
        <dt>{{ k }}</dt>
        <dd>{{ v }}</dd>
      </div>
    </dl>
    <article v-for="f in findings" :key="f.name">
      <b>{{ f.name }}</b>
      <p>{{ f.detail }}</p>
    </article>
    <p v-if="!findings.length">
      本次未发现退出、重启或健康检查失败的记录。业务可用性需单独核实。
    </p>
    <div class="op-line">
      <button @click="$emit('logs')">查看日志</button
      ><button v-if="data.state === 'running'" @click="$emit('stats')">
        查看监控
      </button>
    </div>
  </section>
</template>
<style scoped>
dl {
  display: flex;
  gap: var(--lg);
  flex-wrap: wrap;
  background: var(--wash);
  border-radius: var(--radius);
  padding: var(--pad);
  margin-block: var(--pad);
}
dt {
  font-size: var(--small);
  color: var(--secondary);
}
dd {
  margin: 0;
  font-weight: 600;
}
article {
  border-left: var(--sm) solid var(--amber);
  padding-left: var(--gap);
  margin-block: var(--pad);
}
</style>
