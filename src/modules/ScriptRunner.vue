<script setup lang="ts">
import { ref } from "vue";
import { Modal as AModal, Textarea as ATextarea } from "ant-design-vue";
import { codeOnly } from "../api/sql";
import { useWorkspace } from "../stores/workspace";
const ws = useWorkspace(),
  open = ref(false),
  args = ref(""),
  error = ref(""),
  statements = ref<string[]>([]);
function start() {
  const text = ws.tab!.text;
  const code = codeOnly(text);
  let first = 0;
  statements.value = [];
  for (let i = 0; i <= code.length; i++)
    if (i === code.length || code[i] === ";") {
      const s = text.slice(first, i).trim();
      if (s) statements.value.push(s);
      first = i + 1;
    }
  args.value = JSON.stringify(statements.value.map(() => []));
  error.value = "";
  open.value = true;
}
function submit(plan = false) {
  try {
    const values = JSON.parse(args.value);
    const sql = statements.value;
    if (
      !sql.length ||
      sql.length > 8 ||
      !Array.isArray(values) ||
      values.length !== sql.length ||
      !values.every(Array.isArray)
    )
      throw Error();
    open.value = false;
    args.value = "";
    void ws.runGroup(plan ? sql.map((s) => "EXPLAIN " + s) : sql, values);
  } catch {
    error.value = "请为每条语句提供一个 JSON 参数数组，最多 8 条";
  }
}
</script>
<template>
  <button
    @click="start"
    :disabled="!!ws.tab?.running"
    title="整份脚本、参数绑定与估算计划"
  >
    脚本
  </button>
  <a-modal
    v-model:open="open"
    title="整份脚本 · 单次只读事务"
    ok-text="运行脚本"
    cancel-text="取消"
    @cancel="args = ''"
    @ok="submit()"
  >
    <p>
      {{ ws.current.profile.name }} / {{ ws.current.profile.database }} ·
      {{ statements.length }} 条语句。共用同一个连接，结束时回滚并断开。
    </p>
    <label
      >每条语句对应一组 ? 参数，如 [[42],["上海"]]。无参数请填 []。<a-textarea
        aria-label="脚本参数"
        v-model:value="args"
    /></label>
    <p class="failure">{{ error }}</p>
    <button @click="submit(true)">查看估算计划（EXPLAIN）</button>
  </a-modal>
</template>
