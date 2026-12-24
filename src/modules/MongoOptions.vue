<script setup lang="ts">
import { ref } from "vue";
import { Modal as AModal, Textarea as ATextarea } from "ant-design-vue";
import { api } from "../api/client";
import { mask } from "../api/privacy";
import { useWorkspace } from "../stores/workspace";
const ws = useWorkspace(),
  open = ref(false),
  sort = ref(""),
  projection = ref(""),
  err = ref(""),
  indexes = ref("");
async function show() {
  const t = ws.tab;
  if (!t?.executed) return;
  err.value = "";
  sort.value = JSON.stringify(t.mongo?.sort || {});
  projection.value = JSON.stringify(t.mongo?.projection || {});
  open.value = true;
  indexes.value = "正在读取索引…";
  try {
    const out = await api<{ indexes: string[] }>("execute", {
      id: t.id,
      requestId: crypto.randomUUID(),
      action: "mongo_indexes",
      text: t.executed.split("\n")[0],
    });
    indexes.value = mask(out.indexes.join("\n")) || "无索引";
  } catch {
    indexes.value = "索引读取失败，请检查权限";
  }
}
function parse(s: string, allowed: number[]) {
  const o = JSON.parse(s || "{}");
  if (
    !o ||
    typeof o !== "object" ||
    Array.isArray(o) ||
    Object.values(o).some(
      (v) => !allowed.includes(Number(v)) || typeof v !== "number",
    )
  )
    throw Error();
  return o;
}
async function apply() {
  const t = ws.tab;
  if (!t || t.running) return;
  const before = t.mongo,
    page = t.page,
    total = t.total;
  try {
    t.mongo = {
      sort: parse(sort.value, [1, -1]),
      projection: parse(projection.value, [1, 0]),
    };
  } catch {
    err.value = "请输入 JSON 对象，检查字段值和引号";
    return;
  }
  t.page = 1;
  t.total = undefined;
  await ws.refresh();
  if (t.error) {
    t.mongo = before;
    t.page = page;
    t.total = total;
    err.value = t.error;
    return;
  }
  open.value = false;
}
</script>
<template>
  <button :disabled="!ws.tab?.executed || !!ws.tab.running" @click="show">
    投影与排序
  </button>
  <a-modal
    v-model:open="open"
    title="MongoDB 查询选项"
    ok-text="应用并刷新"
    cancel-text="取消"
    @ok="apply"
  >
    <label
      >投影 · 保留 1 或排除 0，例如 {"name":1}<a-textarea
        v-model:value="projection"
    /></label>
    <label
      >排序 · 升序 1 或降序 -1，例如 {"price":-1}<a-textarea
        v-model:value="sort"
    /></label>
    <h4>索引字段</h4>
    <pre>{{ indexes }}</pre>
    <span class="failure">{{ err }}</span>
  </a-modal>
</template>
<style scoped>
label {
  display: block;
  margin-bottom: var(--pad);
}
pre {
  white-space: pre-wrap;
  max-height: 30vh;
  overflow: auto;
}
</style>
