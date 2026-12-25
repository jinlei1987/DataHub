<script setup lang="ts">
import type { ReleaseRecord } from "./docker-history.vue";
import ComposeSources from "./compose-sources.vue";
import { computed, onMounted, ref, watch } from "vue";
import {
  Modal as AModal,
  Button as AButton,
  Input as AInput,
  Textarea as ATextarea,
  Segmented as ASegmented,
} from "ant-design-vue";
import { ArrowRight, Loader2 } from "lucide-vue-next";
import { preview, request, scrub, type Container } from "./docker-client";

interface Version {
  name: string;
  id: string | null;
  image: string;
  digest: string;
  network: string;
  restart: string;
  ports: string[];
  mounts: number;
  variables: number;
  health: boolean;
}
interface Service {
  project: string;
  service: string;
  directory: string;
  path: string;
  envFiles: string;
  reference: string;
}
interface Plan {
  changes?: string[];
  current: Version;
  next: Version;
  revision: string;
  rollback: boolean;
}
const props = defineProps<{
  assetId: string;
  target: string;
  current: Container;
  entry?: ReleaseRecord;
}>();
const emit = defineEmits<{
  busy: [value: boolean];
  close: [];
  updated: [id: string, info: string, failed?: boolean];
}>();
const mode = ref(
  !props.entry && props.current.state === "running" ? "更新镜像" : "回滚版本",
);
const comparing = computed(() => mode.value === "配置差异");
interface Comparison {
  matches: boolean;
  rows: { label: string; actual: string; desired: string; changed: boolean }[];
}
const diff = ref<Comparison>();
async function compare() {
  if (!ready.value) return;
  diff.value = undefined;
  await perform("正在核对已部署服务和原始配置", async () => {
    const result = await request<Comparison | { cancelled: true }>(
      props.assetId,
      "composeCompare",
      props.current.id,
      context(),
    );
    if (!("cancelled" in result)) diff.value = result;
  });
}
const rollback = computed(() => mode.value === "回滚版本");
const image = ref(props.current.image);
const plan = ref<Plan>();
const compose = computed(() => !!props.current.compose);
const source = ref<Service>();
const yaml = ref("");
const needsYaml = computed(() => source.value?.path === "-");
const ready = computed(
  () =>
    !compose.value ||
    (!!source.value && (!needsYaml.value || !!yaml.value.trim())),
);
function context() {
  if (!source.value) return {};
  const { project, service, directory, path, envFiles } = source.value;
  return {
    project,
    service,
    directory,
    path,
    envFiles,
    name: props.current.name,
    text: needsYaml.value ? yaml.value : "",
  };
}
onMounted(async () => {
  if (!compose.value) return;
  await perform("正在识别 Compose 服务", async () => {
    const data = await request<Service>(
      props.assetId,
      "composeTarget",
      props.current.id,
    );
    if (data.project !== props.current.compose)
      throw new Error("项目已变化，请刷新容器列表");
    source.value = data;
    image.value = data.reference;
  });
});
const progress = ref("");
const error = ref("");
const pending = computed(() => !!progress.value);
const title = computed(() => (rollback.value ? "确认回滚" : "确认更新"));
const fields: [string, (v: Version) => string][] = [
  ["镜像", (v) => v.image],
  ["镜像 ID", (v) => v.digest.slice(7, 19)],
  ["网络", (v) => v.network],
  ["端口", (v) => v.ports.join("、") || "无映射"],
  ["挂载", (v) => v.mounts + " 项"],
  ["环境变量", (v) => v.variables + " 项"],
  ["重启策略", (v) => v.restart],
  ["启动验证", (v) => (v.health ? "健康检查" : "持续运行 3 秒")],
];
watch([image, mode, yaml, () => props.target], () => {
  plan.value = undefined;
  diff.value = undefined;
  error.value = "";
});
async function perform(label: string, action: () => Promise<void>) {
  if (pending.value) return;
  progress.value = label;
  error.value = "";
  emit("busy", true);
  try {
    await action();
  } catch (e) {
    plan.value = undefined;
    error.value = scrub(String(e));
  } finally {
    progress.value = "";
    emit("busy", false);
  }
}
async function inspect(pull = false) {
  if (!ready.value) return;
  const tag = rollback.value ? "" : image.value.trim();
  await perform(pull ? "等待确认拉取镜像" : "正在核对容器配置", async () => {
    plan.value = undefined;
    if (pull) {
      if (
        !(await preview(
          "拉取镜像",
          props.target + "\n" + tag + "\n可能更新本机或远程引擎上的同名标签。",
        ))
      )
        return;
      progress.value = "正在拉取镜像";
      if ((await request(props.assetId, "pull", "", { image: tag })).cancelled)
        return;
    }
    progress.value = "正在核对容器配置";
    const action = compose.value
      ? rollback.value
        ? "composeRollbackPreview"
        : "composeUpdatePreview"
      : rollback.value
        ? "rollbackPreview"
        : "updatePreview";
    const response = await request<Plan | { cancelled: true }>(
      props.assetId,
      action,
      props.current.id,
      { ...context(), image: tag },
    );
    if ("cancelled" in response) return;
    if (
      props.entry &&
      (props.entry.created !== props.current.id ||
        !response.rollback ||
        response.current.digest !== props.entry.afterId ||
        response.next.digest !== props.entry.beforeId)
    ) {
      throw new Error("当前版本或可回滚的镜像与发布记录不符，请刷新后核对");
    }
    plan.value = response;
  });
}
async function apply() {
  const entry = plan.value;
  if (!entry) return;
  let result: { id: string; info: string; failed?: boolean } | undefined;
  await perform("等待系统确认，确认后将切换并检查运行状态", async () => {
    const next = entry.next;
    const ids = [next.digest.slice(7)];
    if (compose.value) ids.unshift(entry.current.digest.slice(7));
    else if (entry.rollback && next.id) ids.push(next.id);
    const reply = await request<{
      cancelled?: boolean;
      created?: string;
      backup?: string;
      historyWarning?: boolean;
      error?: string;
      failed?: boolean;
    }>(
      props.assetId,
      compose.value
        ? entry.rollback
          ? "composeRollback"
          : "composeUpdate"
        : entry.rollback
          ? "rollback"
          : "updateImage",
      props.current.id,
      {
        ...context(),
        image: entry.rollback ? "" : next.image,
        name: entry.current.name,
        revision: entry.revision,
        ids,
      },
    );
    if (reply.cancelled) return;
    if (!reply.created || (!compose.value && !reply.backup))
      throw new Error("切换结果未确认，请刷新核对容器状态");
    const warning = reply.historyWarning
      ? "。本机发布记录未能更新，请核对引擎状态"
      : "";
    if (reply.failed) {
      result = {
        id: reply.created,
        info: scrub(reply.error || "切换失败，请核对当前服务状态") + warning,
        failed: true,
      };
      return;
    }
    result = {
      id: reply.created,
      info:
        (entry.rollback ? "回滚" : "更新") +
        "完成，" +
        (next.health ? "健康检查通过" : "容器持续运行 3 秒") +
        (compose.value
          ? "。原 YAML 未改动，后续整项目部署仍使用文件中的镜像。"
          : "。切换前的容器保留为 " + scrub(reply.backup || "")) +
        warning,
    };
  });
  if (result) emit("updated", result.id, result.info, result.failed);
}
</script>
<template>
  <a-modal
    open
    centered
    :title="compose ? 'Compose 服务更新与回滚' : '更新与回滚'"
    :footer="null"
    :mask-closable="false"
    :keyboard="!pending"
    :closable="!pending"
    @cancel="emit('close')"
    width="min(94vw, 48rem)"
  >
    <div class="release">
      <div class="target">
        <b>{{ scrub(current.name) }}</b> · {{ current.id.slice(0, 12)
        }}<small>{{ scrub(target) }}</small>
      </div>
      <div v-if="source" class="source">
        <b>{{ scrub(source.project) }} / {{ scrub(source.service) }}</b>
        <div v-if="source.envFiles" class="ordered-sources">
          <small>工作目录 {{ scrub(source.directory) }}</small>
          <div>
            <small>配置文件 · 按顺序合并</small>
            <small v-if="needsYaml">原配置来自标准输入</small>
            <ComposeSources v-else :paths="source.path" />
          </div>
          <div>
            <small>环境文件 · 按顺序加载</small>
            <ComposeSources :paths="source.envFiles" environment />
          </div>
        </div>
        <template v-else-if="source.path.includes(',')">
          <small>按以下顺序合并 · 工作目录 {{ scrub(source.directory) }}</small>
          <ComposeSources :paths="source.path" />
        </template>
        <small v-else
          >{{ needsYaml ? "原配置来自标准输入" : scrub(source.path) }} ·
          工作目录 {{ scrub(source.directory) }}</small
        >
        <a-textarea
          v-if="needsYaml"
          v-model:value="yaml"
          aria-label="原 Compose 配置"
          :disabled="pending"
          :rows="3"
          placeholder="粘贴原始 Compose YAML，仅用于核对并重建所选服务"
          autocomplete="off"
          spellcheck="false"
        />
      </div>
      <small v-if="entry"
        >发布记录 · 核对回滚目标 {{ scrub(entry.before) }} ·
        {{ entry.beforeId.slice(7, 19) }}</small
      >
      <a-segmented
        v-else
        v-model:value="mode"
        :disabled="pending"
        :options="
          compose
            ? ['更新镜像', '回滚版本', '配置差异']
            : ['更新镜像', '回滚版本']
        "
      />
      <div v-if="comparing" class="line">
        <span>只读解析原配置，按当前服务核对。环境变量只显示差异数量。</span>
        <a-button :disabled="pending || !ready" @click="compare"
          >核对配置</a-button
        >
      </div>
      <div v-else-if="!rollback" class="line">
        <a-input
          v-model:value="image"
          aria-label="目标镜像"
          :disabled="pending || (compose && !source)"
          placeholder="仓库名:版本"
          @press-enter="image.trim() && inspect()"
        />
        <a-button
          :disabled="pending || !ready || !image.trim()"
          @click="inspect(true)"
          >拉取并预览</a-button
        >
        <a-button
          :disabled="pending || !ready || !image.trim()"
          @click="inspect()"
          >预览本地镜像</a-button
        >
      </div>
      <div v-else class="line">
        <span>{{
          compose
            ? "按记录的镜像 ID 重建上一版本，旧镜像须仍在引擎中。"
            : "按容器 ID 查找上次更新保留的旧版本。"
        }}</span>
        <a-button :disabled="pending || !ready" @click="inspect()"
          >检查旧版本</a-button
        >
      </div>
      <div v-if="plan" class="comparison">
        <table>
          <thead>
            <tr>
              <th>配置对比</th>
              <th>当前版本</th>
              <th><ArrowRight />{{ rollback ? "回滚目标" : "更新目标" }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="[name, value] in fields" :key="name">
              <th>{{ name }}</th>
              <td :title="name === '镜像 ID' ? plan.current.digest : undefined">
                {{ scrub(value(plan.current)) }}
              </td>
              <td
                :title="name === '镜像 ID' ? plan.next.digest : undefined"
                :class="{ changed: value(plan.current) !== value(plan.next) }"
              >
                {{ scrub(value(plan.next)) }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <template v-if="comparing">
        <template v-if="diff">
          <div class="comparison">
            <table>
              <thead>
                <tr>
                  <th>配置项</th>
                  <th>运行配置</th>
                  <th>合并后的 YAML</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="r in diff.rows" :key="r.label">
                  <th>{{ r.label }}</th>
                  <td>{{ scrub(r.actual) }}</td>
                  <td :class="{ changed: r.changed }">
                    {{ scrub(r.desired) }}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
          <div class="note">
            <b>{{
              diff.matches
                ? "服务配置哈希一致"
                : "服务配置哈希不一致，请核对原部署"
            }}</b>
            <div>
              表格仅列常用项。哈希核对会保留 OpsHub
              切换的镜像，表中仍显示原文件的镜像引用。
            </div>
          </div>
        </template>
      </template>
      <div v-else-if="compose" class="note">
        <div v-if="plan?.changes?.length">
          镜像默认设置有变化 · {{ plan.changes.join("、") }}
        </div>
        <b>只替换选中服务，期间会短暂停服，容器可写层会丢失。</b>
        <div>
          不改写 YAML
          和环境文件。重新部署时以原文件为准。验证失败会尝试恢复原版本，卷和挂载目录中的数据不会回滚。
        </div>
      </div>
      <div v-else class="note">
        <div v-if="rollback && plan">
          旧容器 {{ scrub(plan.next.name) }} · {{ plan.next.id?.slice(0, 12) }}
        </div>
        <b v-else-if="plan && plan.current.digest === plan.next.digest"
          >镜像 ID 相同，继续将重新创建容器。</b
        >
        <div v-if="!rollback">
          沿用当前启动命令、环境变量和挂载。新镜像可能新增变量，容器可写层不会复制。
        </div>
        切换会短暂停服，保留原容器。验证失败时尝试恢复，挂载目录和卷中的数据不会回滚。
      </div>
      <div v-if="error" class="failure" role="alert">{{ error }}</div>
      <div class="line footer">
        <span v-if="progress" role="status"
          ><Loader2 class="op-loader" /> {{ progress }}</span
        >
        <a-button :disabled="pending" @click="emit('close')">关闭</a-button>
        <a-button
          v-if="!comparing"
          type="primary"
          :disabled="pending || !plan"
          @click="apply"
          >{{ title }}</a-button
        >
      </div>
    </div>
  </a-modal>
</template>
<style scoped>
.release {
  display: grid;
  gap: var(--pad);
  font-size: var(--font);
  color: var(--text);
  min-width: 0;
  grid-template-columns: minmax(0, 1fr);
  overflow-wrap: anywhere;
}
.target b {
  font-size: var(--lg);
  color: var(--ink);
}
.source {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--sm);
  padding: var(--gap) var(--pad);
  border-radius: var(--radius);
  background: var(--wash);
}
.ordered-sources {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 20em), 1fr));
  gap: var(--sm) var(--pad);
}
.ordered-sources > small {
  grid-column: 1 / -1;
}
.ordered-sources > div {
  min-width: 0;
}
.ordered-sources > div > small:first-child {
  margin-bottom: var(--sm);
  color: var(--text);
  font-weight: 600;
}
.source textarea {
  font-family: var(--mono);
}
.source small,
.target small {
  display: block;
  color: var(--secondary);
  font-size: var(--small);
}
.line {
  display: flex;
  align-items: center;
  gap: var(--gap);
  justify-content: space-between;
}
.line input {
  min-width: 0;
}
.comparison {
  border: 1px solid var(--line);
  border-radius: var(--radius);
  overflow: auto;
  max-height: min(38vh, max(22vh, calc(100vh - 29rem)));
}
table {
  width: 100%;
  table-layout: fixed;
  border-collapse: collapse;
}
th,
td {
  padding: var(--tree-gap) var(--pad);
  text-align: left;
}
th:first-child {
  width: 22%;
  color: var(--secondary);
}
thead {
  background: var(--wash);
  position: sticky;
  top: 0;
}
tbody tr {
  border-top: 1px solid var(--grid);
}
.changed {
  background: var(--tint);
  color: var(--accent);
  font-weight: 600;
}
svg {
  vertical-align: middle;
  width: var(--icon);
  height: var(--icon);
  margin-right: var(--sm);
}
.note {
  margin: 0;
  padding: var(--gap) var(--pad);
  background: var(--wash);
  border-radius: var(--radius);
  font-size: var(--small);
  line-height: 1.7;
}
.note b {
  color: var(--amber);
}
.footer {
  justify-content: flex-end;
}
.footer span {
  margin-right: auto;
  color: var(--accent);
}
.failure {
  color: var(--red);
}
</style>
