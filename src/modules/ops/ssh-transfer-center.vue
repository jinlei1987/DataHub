<script setup lang="ts">
import { computed } from "vue";
import { Modal } from "ant-design-vue";
import {
  ArrowUpFromLine,
  ArrowDownToLine,
  Pause,
  Play,
  X,
  RotateCw,
  LoaderCircle,
  Check,
  AlertCircle,
} from "lucide-vue-next";
import { mask } from "../../api/privacy";
import {
  activeJob,
  sizeLabel,
  useTransfers,
  type Transfer,
} from "../../stores/ssh-transfers";
const props = defineProps<{ host: string; session: string; target: string }>();
const queue = useTransfers();
const tasks = computed(() => queue.jobs.filter((j) => j.host === props.host));
const finished = computed(() =>
  tasks.value.filter((j) => j.phase === "done" || j.phase === "cancelled"),
);
const labels = {
  queued: "排队中",
  scanning: "扫描目录",
  verifying: "校验断点",
  running: "传输中",
  done: "已完成",
  failed: "失败",
  cancelled: "已取消",
};
function status(j: Transfer) {
  return j.stopping ? "正在取消" : j.paused ? "已暂停" : labels[j.phase];
}
function confirm(j: Transfer, action: "retry" | "cancel" | "forget") {
  Modal.confirm({
    title: {
      retry: "在原路径重试传输？",
      cancel: "取消传输？",
      forget: "移除失败记录？",
    }[action],
    content:
      mask(props.target + " · " + j.path) +
      "。" +
      {
        retry: "将校验已传内容，保留已完成文件。",
        cancel: "已完成文件和已创建目录会保留。",
        forget: "移除后不能续传，残留的 .part 文件需要自行清理。",
      }[action],
    okText: { retry: "重试", cancel: "取消传输", forget: "移除" }[action],
    cancelText: "返回",
    onOk: () =>
      action === "retry"
        ? queue.retry(j, props.session)
        : queue.control(j, action),
  });
}
</script>
<template>
  <section class="transfer-center">
    <header class="op-line">
      <strong>{{ mask(target) }}</strong><span class="spacer" /><small
        >最多同时传输 2 项 · 本次运行内可重试</small
      ><button
        :disabled="!finished.length"
        @click="finished.forEach((j) => queue.control(j, 'forget'))"
      >
        清理已结束
      </button>
    </header>
    <div class="task-list">
      <p v-if="!tasks.length">
        尚无任务，在文件管理中选择文件或文件夹上传、下载。
      </p>
      <div v-for="j in tasks" :key="j.id" class="transfer" :class="j.phase">
        <component
          :is="
            j.request.action === 'upload' ? ArrowUpFromLine : ArrowDownToLine
          "
          :aria-label="j.request.action === 'upload' ? '上传' : '下载'"
        />
        <div class="details">
          <b :title="mask(j.path)">{{ mask(j.request.name) }}</b><small
            :title="mask(j.path)"
            >{{
              mask(
                j.current && j.current !== j.request.name ? j.current : j.path,
              )
            }}</small
          >
        </div>
        <div class="details">
          <progress
            :value="j.phase === 'done' ? 1 : j.total ? j.bytes / j.total : 0"
            max="1"
            aria-label="传输进度"
          />
          <small
            >{{ sizeLabel(j.bytes) }} / {{ sizeLabel(j.total) }} ·
            {{
              j.phase === "done"
                ? 100
                : j.total
                  ? Math.floor((100 * j.bytes) / j.total)
                  : 0
            }}%
            <template v-if="j.count > 1"
              >· {{ j.completed }}/{{ j.count }} 项</template
            ></small
          >
        </div>
        <div class="details">
          <span class="op-line"
            ><Check v-if="j.phase === 'done'" /><AlertCircle
              v-else-if="j.error"
            /><LoaderCircle
              v-else-if="activeJob(j) && !j.paused"
              class="spin"
            />{{ status(j) }}</span
          >
          <small v-if="j.phase === 'running' && !j.paused"
            >{{ sizeLabel(j.speed) }}/s</small
          >
        </div>
        <div class="op-line controls">
          <template v-if="activeJob(j)">
            <button
              :title="j.paused ? '继续传输' : '暂停传输'"
              :disabled="j.pending || j.stopping"
              @click="queue.control(j, j.paused ? 'resume' : 'pause')"
            >
              <component :is="j.paused ? Play : Pause" />
            </button>
            <button
              title="取消传输"
              :disabled="j.pending || j.stopping"
              @click="confirm(j, 'cancel')"
            >
              <X />
            </button>
          </template>
          <template v-else>
            <button
              v-if="j.error"
              title="重试传输"
              @click="confirm(j, 'retry')"
            >
              <RotateCw />
            </button>
            <button
              title="移除记录"
              @click="
                j.error ? confirm(j, 'forget') : queue.control(j, 'forget')
              "
            >
              <X />
            </button>
          </template>
        </div>
        <small v-if="j.error" class="failure">{{ mask(j.error) }}</small>
      </div>
    </div>
  </section>
</template>
<style scoped>
.transfer-center {
  display: flex;
  flex-direction: column;
  min-height: 0;
  height: 100%;
}
header {
  padding: var(--sm) var(--pad);
  border-bottom: 1px solid var(--line);
}
.task-list {
  overflow: auto;
}
.task-list p {
  text-align: center;
  color: var(--secondary);
  padding: var(--lg);
}
.transfer {
  display: grid;
  grid-template-columns: var(--op-size) minmax(0, 1.4fr) minmax(0, 1fr) 8em 6em;
  align-items: center;
  padding: var(--gap) var(--pad);
  gap: var(--gap);
  border-bottom: 1px solid var(--grid);
}
.transfer > svg,
.spin {
  color: var(--accent);
}
.details {
  display: grid;
  gap: var(--sm);
  min-width: 0;
}
.details > * {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.controls {
  justify-content: end;
}
progress {
  width: 100%;
  height: var(--gap);
  appearance: none;
  border: 0;
  overflow: hidden;
  border-radius: var(--radius);
  --progress-color: var(--accent);
  background: var(--grid);
}
.done .details span {
  color: var(--green);
}
.done progress {
  --progress-color: var(--green);
}
progress::-webkit-progress-bar {
  background: var(--grid);
}
progress::-webkit-progress-value {
  background: var(--progress-color);
  border-radius: var(--radius);
}
progress::-moz-progress-bar {
  background: var(--progress-color);
}
header strong {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
header small {
  white-space: nowrap;
}
.failure {
  grid-column: 2/-1;
  overflow-wrap: anywhere;
}
.failure,
.failed span {
  color: var(--red);
}
@media (prefers-reduced-motion: no-preference) {
  .spin {
    animation: rotate 1s linear infinite;
  }
}
@keyframes rotate {
  to {
    transform: rotate(360deg);
  }
}
</style>
