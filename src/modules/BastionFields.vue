<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  Checkbox as ACheckbox,
  Select as ASelect,
  Button as AButton,
} from "ant-design-vue";
import { RefreshCw } from "lucide-vue-next";
import { api, windows, type Binding, bindingLabel } from "../api/client";
import { mask } from "../api/privacy";

const props = defineProps<{ kind: string; disabled: boolean }>();
const binding = defineModel<Binding>();
const sessions = ref<{ binding: Binding; localPort: number }[]>([]);
const busy = ref(false),
  error = ref("");
const sources = [
  ...(!windows ? [{ value: "tianyue", label: "天玥 · Bastion" }] : []),
  { value: "generic", label: "通用实时映射" },
];
let sequence = 0;
function changeSource(source: string) {
  binding.value = {
    source,
    asset: "",
    gateway: "",
    service: "",
    servicePort: 0,
    targetId: "",
    session: "",
  };
}
const selected = computed(() => {
  const b = binding.value;
  if (!b?.session) return;
  const hits = sessions.value.filter((s) => s.binding.targetId === b.targetId);
  return hits.length === 1 ? hits[0].binding.session : b.session;
});
const options = computed(() => {
  const rows = sessions.value.map((s) => ({
    value: s.binding.session,
    label: mask(bindingLabel(s.binding)) + " → " + s.localPort,
  }));
  const b = binding.value;
  if (b?.session && !rows.some((r) => r.value === selected.value))
    rows.unshift({
      value: b.session,
      label: mask(bindingLabel(b)) + " · 上次选择",
    });
  return rows;
});
function choose(id: string) {
  const session = sessions.value.find((s) => s.binding.session === id);
  if (session) binding.value = session.binding;
}
async function refresh() {
  const seq = ++sequence;
  error.value = "";
  sessions.value = [];
  busy.value = false;
  if (!binding.value) return;
  busy.value = true;
  try {
    const result = await api<typeof sessions.value>("bastion_sessions", {
      source: binding.value.source,
      kind: props.kind,
    });
    if (seq === sequence) sessions.value = result;
  } catch (e) {
    if (seq === sequence) error.value = String(e);
  } finally {
    if (seq === sequence) busy.value = false;
  }
}
watch([() => binding.value?.source, () => props.kind], refresh, {
  immediate: true,
});
</script>
<template>
  <div class="bastion-fields">
    <div class="bastion-line">
      <a-checkbox
        :checked="!!binding"
        :disabled="disabled"
        @change="
          binding ? (binding = undefined) : changeSource(sources[0].value)
        "
        >通过堡垒机</a-checkbox
      >
      <small v-if="binding">127.0.0.1 · 自动识别端口</small>
    </div>
    <template v-if="binding">
      <div class="bastion-line">
        <a-select
          aria-label="堡垒机客户端"
          :value="binding.source"
          :disabled="disabled"
          :options="sources"
          @change="(v) => changeSource(String(v))"
        />
        <a-select
          show-search
          option-filter-prop="label"
          aria-label="堡垒机服务"
          :value="selected"
          :loading="busy"
          :disabled="disabled"
          :options="options"
          placeholder="选择已打开的设备和服务"
          not-found-content="请先在堡垒机打开服务"
          @change="(v) => choose(String(v))"
        />
        <a-button
          :disabled="disabled"
          aria-label="重新识别端口"
          title="重新识别端口"
          :aria-busy="busy"
          @click="!busy && refresh()"
          ><RefreshCw
        /></a-button>
      </div>
      <small v-if="error" role="alert" class="failure">{{ error }}</small>
      <small
        v-else-if="
          binding.session &&
          !busy &&
          !sessions.some((s) => s.binding.session === selected)
        "
        role="alert"
        class="failure"
        >原会话失效或有多个匹配项，请在堡垒机打开服务后重新选择。</small
      >
    </template>
  </div>
</template>
<style scoped>
.bastion-fields {
  display: grid;
  grid-column: 1/-1;
  gap: var(--gap);
  min-width: 0;
}
.bastion-line {
  display: flex;
  align-items: center;
  gap: var(--gap);
  min-width: 0;
}
.bastion-line .ant-checkbox-wrapper {
  display: inline-flex;
  align-items: center;
  gap: 0;
}
.bastion-line .ant-select:nth-child(2) {
  flex: 1;
  min-width: 0;
}
.bastion-line .ant-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding-inline: var(--gap);
}
.bastion-line small {
  margin-left: auto;
  color: var(--secondary);
  font-size: var(--small);
}
</style>
