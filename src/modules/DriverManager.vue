<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import {
  Modal as AModal,
  Button as AButton,
  Select as ASelect,
  message,
} from "ant-design-vue";
import { Upload, CheckCircle2 } from "lucide-vue-next";
import { api, desktop, engines, type Kind } from "../api/client";

type Driver = {
  id: string;
  driverClass: string;
  version: string;
  name: string;
  inUse?: boolean;
  missing?: boolean;
};
type Catalog = { items: Driver[]; defaultId: string };
type Candidate = { info: Driver; token: string; file: string };
const props = defineProps<{
  kind: Kind;
  modelValue?: string;
  useDefault: boolean;
  wide: boolean;
  disabled: boolean;
}>();
const emit = defineEmits<{
  (e: "update:modelValue", id: string): void;
  (e: "ready", ready: boolean): void;
}>();
const catalog = ref<Catalog>({ items: [], defaultId: "" }),
  candidate = ref<Candidate>(),
  removing = ref<Driver>();
const open = ref(false),
  busy = ref(false),
  error = ref(""),
  selected = ref<string>();
const driverLabel = (d: Driver) =>
  [
    d.id ? "自定义" : "内置",
    d.version,
    d.id ? d.id.slice(0, 8) : "",
    d.id === catalog.value.defaultId ? "默认" : "",
    d.missing ? "文件缺失" : "",
  ]
    .filter(Boolean)
    .join(" · ");
const options = computed(() =>
  catalog.value.items.map((d) => ({
    value: d.id || "builtin",
    label: driverLabel(d),
    summary: [d.version, d.id ? "自定义" : "内置", d.missing ? "文件缺失" : ""]
      .filter(Boolean)
      .join(" · "),
    disabled: d.missing,
  })),
);
let disposed = false,
  unlisten: (() => void) | undefined;
const dropdownOpen = ref(false);
function closeDropdown(event: KeyboardEvent) {
  if (!dropdownOpen.value) return;
  // 先收起版本列表，避免同一次 Esc 继续关闭整个连接窗口。
  event.stopPropagation();
  dropdownOpen.value = false;
}
function choose(id: string | undefined) {
  selected.value = id;
  emit("update:modelValue", id ?? "");
}
watch(
  () => [busy.value, selected.value, catalog.value] as const,
  () => {
    emit(
      "ready",
      !busy.value &&
        catalog.value.items.some((d) => !d.missing && d.id === selected.value),
    );
  },
  { immediate: true },
);
async function load(initial = false, prefer?: string) {
  const data = await api<Catalog>("driver_list", { kind: props.kind });
  if (disposed) return;
  catalog.value = data;
  const wanted =
    prefer ??
    (initial
      ? props.useDefault
        ? data.defaultId
        : (props.modelValue ?? "")
      : selected.value);
  if (data.items.some((d) => d.id === wanted)) choose(wanted);
  else if (initial && !props.useDefault) {
    // 已保存的驱动消失时禁止无提示地换用其他版本。
    selected.value = undefined;
    error.value = "原驱动不可用，请重新选择或导入对应版本。";
  } else
    choose(data.items.find((d) => d.id === data.defaultId && !d.missing)?.id);
}
async function run(action: () => Promise<void>) {
  if (busy.value || props.disabled) return;
  busy.value = true;
  error.value = "";
  try {
    await action();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
function inspect(dropped = false) {
  if (!open.value || candidate.value || removing.value) return;
  void run(async () => {
    candidate.value =
      (await api<Candidate | null>("driver_inspect", {
        kind: props.kind,
        dropped,
      })) ?? undefined;
  });
}
function trust() {
  const item = candidate.value;
  if (!item) return;
  void run(async () => {
    candidate.value = undefined;
    const id = await api<string>("driver_import", { token: item.token });
    await load(false, id);
    message.success("已导入并为当前表单选择此版本");
  });
}
function action(cmd: "test" | "default" | "remove" | "clear", d: Driver) {
  void run(async () => {
    removing.value = undefined;
    const result = await api<{ driver: string }>(
      "driver_" + (cmd === "clear" ? "default" : cmd),
      {
        kind: props.kind,
        id: cmd === "clear" ? "" : d.id,
      },
    );
    if (cmd === "test") message.success("加载成功 · " + result.driver);
    else {
      await load();
      message.success(
        cmd === "remove"
          ? "已移除本机副本"
          : cmd === "clear"
            ? "已取消默认版本"
            : "已设为新连接的默认版本",
      );
    }
  });
}
function close() {
  if (busy.value) return;
  candidate.value = undefined;
  removing.value = undefined;
  open.value = false;
  error.value = "";
}
onMounted(async () => {
  if (!desktop) return;
  void run(() => load(true));
  const { listen } = await import("@tauri-apps/api/event");
  const stop = await listen("driver-drop", () => inspect(true)).catch(
    () => undefined,
  );
  if (disposed) stop?.();
  else unlisten = stop;
});
onUnmounted(() => {
  disposed = true;
  unlisten?.();
});
</script>
<template>
  <div
    class="driver-field"
    @keydown.esc.capture="closeDropdown"
    :class="{ 'field-wide': wide }"
  >
    <div class="driver-heading">
      <span>驱动版本</span>
      <button
        type="button"
        aria-label="管理驱动"
        :disabled="disabled || !desktop"
        @click="open = true"
      >
        管理
      </button>
    </div>
    <a-select
      aria-label="驱动版本"
      :placeholder="
        busy ? '读取驱动…' : desktop ? '请选择或导入驱动' : '桌面端可用'
      "
      :disabled="disabled || busy || !options.length"
      :open="dropdownOpen"
      @dropdown-visible-change="dropdownOpen = $event"
      option-label-prop="summary"
      :options="options"
      :value="selected === undefined ? undefined : selected || 'builtin'"
      @change="(v) => choose(v === 'builtin' ? '' : String(v))"
    />
  </div>
  <a-modal
    :open="open"
    :title="engines[kind][0] + ' · 驱动管理'"
    :footer="null"
    :width="560"
    :mask-closable="false"
    :closable="!busy"
    :keyboard="!busy"
    @cancel="close"
    destroy-on-close
  >
    <div class="manager">
      <template v-if="candidate">
        <strong>确认信任此 JDBC 驱动？</strong>
        <div class="entry">
          <b>{{ candidate.file }}</b>
          <span>{{ candidate.info.name }} · {{ candidate.info.version }}</span>
          <code>{{ candidate.info.driverClass }}</code>
          <small>SHA-256</small><code>{{ candidate.info.id }}</code>
        </div>
        <p class="warning">
          JAR
          将以当前用户权限运行，连接时可以读取账号、密码和查询数据。仅在确认来源可信后加载。
        </p>
        <div class="actions">
          <a-button @click="candidate = undefined">取消导入</a-button
          ><a-button type="primary" @click="trust">信任并加载</a-button>
        </div>
      </template>
      <template v-else-if="removing">
        <strong>移除 {{ driverLabel(removing) }}？</strong>
        <p>只移除 DataHub 内的驱动副本，保留导入时选择的原文件。</p>
        <div class="actions">
          <a-button @click="removing = undefined">取消</a-button
          ><a-button danger @click="action('remove', removing)"
            >确认移除</a-button
          >
        </div>
      </template>
      <template v-else>
        <button class="dropzone" :disabled="busy" @click="inspect()">
          <Upload />{{ busy ? "正在处理…" : "选择或拖入 JDBC 驱动包"
          }}<small>单个独立 JAR，最多 64 MiB</small>
        </button>
        <span class="muted"
          >默认版本仅用于新连接。测试加载会校验驱动和地址格式，登录验证请用「测试连接」。</span
        >
        <div class="entries">
          <article
            class="entry"
            v-for="d in catalog.items"
            :key="d.id"
            :class="{ chosen: d.id === selected }"
          >
            <strong
              ><CheckCircle2 v-if="d.id === selected" />{{
                driverLabel(d)
              }}</strong
            >
            <span>{{ d.name }}</span>
            <code v-if="d.driverClass !== d.name">{{ d.driverClass }}</code>
            <details v-if="d.id">
              <summary>SHA-256</summary>
              <code>{{ d.id }}</code>
            </details>
            <div class="actions">
              <a-button
                size="small"
                :disabled="busy || d.missing"
                @click="action('test', d)"
                >测试加载</a-button
              >
              <a-button
                v-if="d.id !== catalog.defaultId"
                size="small"
                :disabled="busy || d.missing"
                @click="action('default', d)"
                >设为默认</a-button
              >
              <a-button
                v-else-if="d.id && !catalog.items.some((item) => !item.id)"
                size="small"
                :disabled="busy"
                @click="action('clear', d)"
                >取消默认</a-button
              >
              <a-button
                v-if="d.id"
                size="small"
                danger
                :disabled="busy || d.inUse || d.id === catalog.defaultId"
                @click="removing = d"
                >{{ d.inUse ? "使用中" : "移除" }}</a-button
              >
              <span class="spacer" />
              <a-button
                size="small"
                :disabled="busy || d.missing"
                type="primary"
                @click="
                  choose(d.id);
                  close();
                "
                >使用此版本</a-button
              >
            </div>
          </article>
        </div>
        <span v-if="!catalog.items.length && !busy" class="muted"
          >尚未安装此数据库的驱动</span
        >
      </template>
      <p v-if="error" role="alert" class="failure">{{ error }}</p>
    </div>
  </a-modal>
</template>
<style scoped>
.driver-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.driver-heading button {
  height: auto;
  padding: 0;
  color: var(--accent);
  font-size: var(--small);
}
.driver-heading button:not(:disabled):hover {
  background: transparent;
  color: var(--accent);
  text-decoration: underline;
}
.driver-field .ant-select {
  min-width: 0;
  width: 100%;
}
.entry strong,
.dropzone {
  display: flex;
  align-items: center;
  gap: var(--gap);
}
.manager,
.entry,
.entries {
  display: flex;
  flex-direction: column;
  gap: var(--gap);
  min-width: 0;
  overflow-wrap: anywhere;
}
.manager {
  padding-top: var(--gap);
  font-size: var(--font);
}
.entries {
  max-height: 46vh;
  overflow: auto;
}
.entry,
.dropzone {
  padding: var(--pad);
  border: 1px solid var(--line);
  border-radius: var(--radius);
}
.entry.chosen {
  border-color: var(--accent);
}
.entry.chosen strong,
.dropzone {
  color: var(--accent);
}
.entry code,
details,
.dropzone small {
  color: var(--secondary);
  font-size: var(--small);
  user-select: text;
}
.dropzone {
  height: auto;
  background: var(--wash);
  border-style: dashed;
  justify-content: center;
}
.manager .actions {
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: var(--gap);
}
.warning {
  color: var(--amber);
}
</style>
