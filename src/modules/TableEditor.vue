<script setup lang="ts">
import { computed, ref } from "vue";
import {
  Modal as AModal,
  Input as AInput,
  InputPassword as AInputPassword,
  Textarea as ATextarea,
  Select as ASelect,
  Checkbox as ACheckbox,
  message,
} from "ant-design-vue";
import { KeyRound, Plus } from "lucide-vue-next";
import { api, names, type Field } from "../api/client";
import { mask } from "../api/privacy";
import { useWorkspace } from "../stores/workspace";
const ws = useWorkspace();
const result = computed(() => ws.tab?.result);
const titles = {
  cell: "编辑单元格",
  rename: "重命名字段",
  comment: "编辑字段注释",
  add: "新增可空字段",
};
type Kind = keyof typeof titles;
interface Plan {
  token: string;
  sql: string;
  old: string | null;
}
interface Draft {
  kind: Kind;
  column: string;
  old: string | null;
  value: string;
  nil: boolean;
  nullable: boolean;
  keys?: Record<string, string>;
  version?: string;
}
const draft = ref<Draft>(),
  plan = ref<Plan>(),
  password = ref(""),
  busy = ref(false),
  problem = ref("");
const options = [
  "VARCHAR(255)",
  "TEXT",
  "INTEGER",
  "BIGINT",
  "DECIMAL(18,2)",
  "DATE",
].map((value) => ({ label: value, value }));
const nextValue = computed(() =>
  draft.value?.nil ? null : draft.value?.value,
);
const valid = computed(() => {
  const d = draft.value;
  if (!d || !ws.canDesign || busy.value) return false;
  if (plan.value) return !!password.value.trim();
  return (
    d.column.trim() &&
    (d.kind === "cell" || d.nil || d.value.trim()) &&
    d.old !== nextValue.value
  );
});
function canEdit(i: number, j: number) {
  const r = result.value;
  if (!ws.canDesign || !r?.versions?.[i] || !r.fields?.[j]?.editable)
    return false;
  return (
    !r.rows[i][j]?.includes("****") &&
    r.fields.every(
      (f, k) =>
        !f.primary || (r.rows[i][k] != null && !r.rows[i][k]?.includes("****")),
    )
  );
}
function editCell(i: number, j: number, nil = false) {
  const r = result.value,
    f = r?.fields?.[j];
  if (!r || !f || !canEdit(i, j) || (nil && !f.nullable)) return;
  const old = r.rows[i][j];
  const keys = Object.fromEntries(
    r.fields!.flatMap((field, k) =>
      field.primary ? [[field.name, r.rows[i][k]!]] : [],
    ),
  );
  draft.value = {
    kind: "cell",
    column: f.name,
    old,
    value: old ?? "",
    nil,
    nullable: f.nullable,
    keys,
    version: r.versions![i],
  };
}
defineExpose({ canEdit, editCell });
function design(kind: Exclude<Kind, "cell">, field?: Field) {
  if (!ws.canDesign) return;
  const old = kind === "rename" ? field!.name : (field?.comment ?? null);
  draft.value = {
    kind,
    column: field?.name ?? "",
    old,
    value: kind === "add" ? options[0].value : (old ?? ""),
    nil: false,
    nullable: kind === "comment",
  };
}
function cancel() {
  if (busy.value) return;
  const token = plan.value?.token;
  if (token)
    void api("edit_discard", { token }).catch(() =>
      message.warning("未能立即释放预览，5 分钟后失效"),
    );
  else draft.value = undefined;
  plan.value = undefined;
  password.value = "";
  problem.value = "";
}
async function submit() {
  const d = draft.value,
    t = ws.tab,
    r = result.value;
  if (!valid.value || !d || !t || !r?.object) return;
  busy.value = true;
  problem.value = "";
  try {
    if (!plan.value) {
      const change = {
        kind: d.kind,
        column: d.column,
        table: r.object,
        value: nextValue.value,
        keys: d.keys,
        version: d.version,
      };
      const preview = await api<Plan>("edit_preview", { id: t.id, change });
      if (
        ws.tab !== t ||
        r !== result.value ||
        (["cell", "comment"].includes(d.kind) && d.old !== preview.old)
      ) {
        await api("edit_discard", { token: preview.token });
        throw Error("内容已变化，请重新打开表");
      }
      plan.value = preview;
      return;
    }
    await api("edit_apply", {
      token: plan.value.token,
      password: password.value,
    });
    draft.value = undefined;
    plan.value = undefined;
    message.success("已提交，变更前副本保留 7 天");
    ws.invalidate(t.id);
    // 仅重新读取本次编辑对应的完整单表预览，不运行后来改写的 SQL。
    if (ws.tab === t && t.executed === t.text.trim()) {
      await ws.run();
      if (d.kind !== "cell" && ws.tab === t && result.value?.fields)
        ws.pane = "structure";
    }
  } catch (e) {
    problem.value = String(e);
  } finally {
    password.value = "";
    busy.value = false;
  }
}
</script>
<template>
  <section v-if="ws.pane === 'structure' && result?.fields" class="structure">
    <div class="design-tools">
      <strong>{{ result.object }}</strong>
      <span class="muted">{{
        !ws.canDesign
          ? "当前表结构只读"
          : !result.versions
            ? "无可用主键，数据只读"
            : "可在结果集中双击修改普通字段"
      }}</span>
      <div class="spacer" />
      <button :disabled="!ws.canDesign" @click="design('add')">
        <Plus />新增字段
      </button>
    </div>
    <table>
      <thead>
        <tr>
          <th>字段名</th>
          <th>类型</th>
          <th>可空</th>
          <th>注释</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="field in result.fields" :key="field.name">
          <td>
            <KeyRound v-if="field.primary" aria-label="主键" /> {{ field.name }}
            <small v-if="field.generated">自动生成</small>
          </td>
          <td>{{ field.type }}</td>
          <td>{{ field.nullable ? "是" : "否" }}</td>
          <td>{{ field.comment || "—" }}</td>
          <td>
            <button :disabled="!ws.canDesign" @click="design('rename', field)">
              重命名
            </button>
            <button
              v-if="ws.current.profile.kind === 'postgres'"
              :disabled="!ws.canDesign || field.comment?.includes('****')"
              @click="design('comment', field)"
            >
              编辑注释
            </button>
          </td>
        </tr>
      </tbody>
    </table>
  </section>
  <a-modal
    :open="!!draft"
    :title="draft ? titles[draft.kind] : ''"
    :closable="!busy"
    :mask-closable="false"
    :keyboard="!busy"
    destroy-on-close
    :cancel-text="plan ? '返回修改' : '取消'"
    :ok-text="plan ? '验证密码并提交' : '预览 SQL'"
    :confirm-loading="busy"
    :ok-button-props="{ disabled: !valid }"
    :cancel-button-props="{ disabled: busy }"
    @cancel="cancel"
    @ok="submit"
  >
    <div class="edit-form" v-if="draft">
      <strong
        >{{ names[ws.current.profile.env] }} · {{ ws.current.profile.name }} ·
        {{ ws.current.profile.host }}:{{ ws.current.profile.port }} /
        {{ ws.current.profile.database }} / {{ result?.object }}</strong
      >
      <span v-if="draft.keys"
        >主键　{{
          Object.entries(draft.keys)
            .map(([k, v]) => k + " = " + v)
            .join(" · ")
        }}</span
      >
      <template v-if="draft.kind !== 'add'"
        ><span>{{ draft.column }} · 原值</span
        ><code>{{
          draft.old === null ? "NULL" : JSON.stringify(draft.old)
        }}</code></template
      >
      <p v-if="draft.kind === 'rename'">
        重命名可能导致外部 SQL 失效，请确认依赖。
      </p>
      <p v-if="draft.kind === 'add'">
        新字段允许 NULL。回收站保留原结构，不会自动删除新增字段。
      </p>
      <template v-if="!plan">
        <template v-if="draft.kind === 'add'">
          <a-input
            v-model:value="draft.column"
            placeholder="新字段名"
            :disabled="busy"
          />
          <a-select
            v-model:value="draft.value"
            :options="options"
            :disabled="busy"
          />
        </template>
        <a-input
          v-else-if="draft.kind === 'rename'"
          v-model:value="draft.value"
          placeholder="新字段名"
          :disabled="busy"
        />
        <a-textarea
          v-else
          v-model:value="draft.value"
          placeholder="新值"
          :rows="3"
          :disabled="busy || draft.nil"
        />
        <a-checkbox
          v-if="draft.nullable"
          v-model:checked="draft.nil"
          :disabled="busy"
          >{{ draft.kind === "comment" ? "清空注释" : "设为 NULL" }}</a-checkbox
        >
      </template>
      <template v-else>
        <span>新值</span
        ><code>{{
          nextValue === null ? "NULL" : mask(JSON.stringify(nextValue) ?? "")
        }}</code>
        <code>{{ mask(plan.sql) }}</code>
        <span class="muted"
          >提交前验证当前连接密码，先加密备份{{
            draft.kind === "cell" ? "旧值" : "字段定义"
          }}，保留 7 天。</span
        >
        <a-input-password
          v-model:value="password"
          placeholder="当前连接密码"
          autocomplete="off"
          :disabled="busy"
          @pressEnter="submit"
        />
      </template>
      <span class="failure" v-if="problem" role="alert">{{ problem }}</span>
    </div>
  </a-modal>
</template>
<style scoped>
.structure {
  overflow: auto;
  flex: 1;
  min-height: 0;
  user-select: text;
}
.design-tools,
.edit-form {
  display: flex;
  gap: var(--pad);
  padding: var(--pad);
  align-items: center;
}
.edit-form {
  flex-direction: column;
  align-items: stretch;
  overflow-wrap: anywhere;
  padding-inline: 0;
  max-height: 60vh;
  overflow: auto;
}
.edit-form p {
  color: var(--amber);
  margin: 0;
}
.edit-form code {
  font-family: var(--mono);
  white-space: pre-wrap;
  background: var(--wash);
  border-radius: var(--radius);
  padding: var(--gap);
  max-height: calc(var(--head) * 3);
  overflow: auto;
}
.structure table {
  width: 100%;
  border-collapse: collapse;
  text-align: left;
}
.structure th {
  position: sticky;
  top: 0;
  background: var(--wash);
  color: var(--secondary);
}
.structure td,
.structure th {
  padding: var(--gap) var(--pad);
  border-bottom: 1px solid var(--line);
  white-space: nowrap;
}
.structure td:nth-child(4) {
  max-width: 40vw;
  white-space: normal;
  overflow-wrap: anywhere;
}
.structure td svg {
  color: var(--amber);
  vertical-align: middle;
}
.structure button:not(:disabled) {
  color: var(--accent);
}
.structure tbody tr:hover {
  background: var(--hover);
}
</style>
