<script setup lang="ts">
import CellDiff from "../components/cell-diff.vue";
import { targetLabel } from "../api/client";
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
  json?: boolean;
  native?: boolean;
  expanded?: boolean;
  diff?: boolean;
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
const jsonError = computed(() => {
  const d = draft.value;
  if (!d?.json || d.nil) return "";
  try {
    JSON.parse(d.value);
    return "";
  } catch {
    return "JSON 格式无效，请检查引号、逗号和括号";
  }
});
// 仅改动字面量外的空白，避免转换大整数、改变 Unicode 转义或丢失重复键。
function pretty() {
  const d = draft.value;
  if (!d || jsonError.value) return;
  let depth = 0,
    result = "";
  const tokens =
    d.value.match(/"(?:[^"\\]|\\.)*"|[^\s{}[\],:"]+|[{}[\],:]/g) ?? [];
  const line = () => "\n" + "  ".repeat(Math.min(depth, 32));
  for (const [i, t] of tokens.entries()) {
    if (t === "{" || t === "[") {
      depth++;
      result += t + (["]", "}"].includes(tokens[i + 1]) ? "" : line());
    } else if (t === "}" || t === "]") {
      depth--;
      result += (["[", "{"].includes(tokens[i - 1]) ? "" : line()) + t;
    } else result += t === "," ? "," + line() : t === ":" ? ": " : t;
  }
  d.value = result;
}
const valid = computed(() => {
  const d = draft.value;
  if (!d || !ws.canDesign || busy.value || jsonError.value) return false;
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
  const native = /^jsonb?$/i.test(f.base || f.type);
  draft.value = {
    native,
    json: native,
    expanded: native || (old?.length ?? 0) > 180,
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
defineExpose({ canEdit, editCell, design });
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
    ws.invalidate(t.id, t.object);
    if (d.keys) t.locate = { keys: d.keys, column: d.column };
    // 结构变更只刷新元数据，普通查询仅在原始预览 SQL 未被改写时刷新。
    if (ws.tab === t && (t.view !== "query" || t.executed === t.text.trim()))
      await ws.refresh();
  } catch (e) {
    problem.value = String(e);
  } finally {
    password.value = "";
    busy.value = false;
  }
}
</script>
<template>
  <a-modal
    :open="!!draft"
    :width="draft?.expanded ? 'min(94vw, var(--object-drawer))' : undefined"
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
        {{ targetLabel(ws.current.profile) }} /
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
        <div v-if="draft.kind === 'cell'" class="op-line">
          <b>{{ draft.column }}</b><span class="spacer" />
          <a-checkbox
            v-model:checked="draft.json"
            :disabled="draft.native || busy"
            >JSON</a-checkbox
          >
          <button
            v-if="draft.json"
            :disabled="!!jsonError || draft.nil || busy"
            @click="pretty"
          >
            格式化
          </button>
          <button v-if="!draft.diff" @click="draft.expanded = !draft.expanded">
            {{ draft.expanded ? "收起" : "展开编辑" }}
          </button>
          <button
            :disabled="busy || draft.nil"
            @click="
              draft.diff = !draft.diff;
              draft.expanded = true;
            "
          >
            {{ draft.diff ? "返回编辑" : "对比修改" }}
          </button>
        </div>
        <p v-if="jsonError" role="alert">{{ jsonError }}</p>
        <CellDiff
          v-if="draft.diff && !draft.nil"
          :old="draft.old ?? ''"
          :value="draft.value"
        />
        <template v-else-if="draft.kind === 'add'">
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
          :rows="draft.expanded ? 14 : 3"
          :class="{ wide: draft.expanded }"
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
textarea.wide {
  font-family: var(--mono);
}
.edit-form {
  display: flex;
  gap: var(--pad);
  padding: var(--pad);
  align-items: center;
}
textarea.wide {
  font-family: var(--mono);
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
</style>
