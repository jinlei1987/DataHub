<script setup lang="ts">
import { computed, ref, onBeforeUnmount } from "vue";
import {
  Modal as AModal,
  Button as AButton,
  InputPassword as AInputPassword,
  message,
  Modal,
} from "ant-design-vue";
import { api, names, type Connection, type Result } from "../api/client";
import { displayResult, isSensitiveName, mask } from "../api/privacy";
import {
  patch,
  changed,
  describe,
  defaultLabel,
  type Definition,
} from "../api/schema";
import { useWorkspace } from "../stores/workspace";
const props = defineProps<{
  source: Connection;
  target: Connection;
  left: string;
  right: string;
}>();
const ws = useWorkspace();
type Diff = {
  title: string;
  detail: string;
  type: "schema" | "insert" | "batch" | "readonly";
  edit?: ReturnType<typeof patch>;
  values?: Record<string, string | null>;
  cells?: {
    column: string;
    value: string | null;
    keys: Record<string, string>;
    version: string;
    old: string | null;
  }[];
};
const rows = ref<Diff[]>([]),
  chosen = ref<number[]>([]),
  pending = ref(false),
  visible = ref(false),
  error = ref(""),
  password = ref(""),
  preview = ref<{ token: string; sql: string }>(),
  schemaVersion = ref(""),
  mode = ref("");
const selected = computed(() => chosen.value.map((i) => rows.value[i]));
const label = (c: Connection, t: string) =>
  [names[c.profile.env], c.profile.name, c.profile.database, t].join(" / ");
const title = computed(
  () =>
    label(props.source, props.left) + " → " + label(props.target, props.right),
);
let alive = true;
function discard() {
  if (preview.value)
    void api("edit_discard", { token: preview.value.token }).catch(() => {});
  preview.value = undefined;
  password.value = "";
}
onBeforeUnmount(() => {
  alive = false;
  discard();
});
async function read<T>(c: Connection, table: string, action: string, page = 1) {
  if (!alive) throw Error("已关闭");
  return api<T>("execute", {
    id: c.id,
    action,
    requestId: crypto.randomUUID(),
    text:
      action === "browse"
        ? JSON.stringify({
            object: table,
            page,
            size: 500,
            filters: [],
            sorts: [],
            any: false,
            count: false,
          })
        : table,
  });
}
type Meta = { indexes: string[]; references: string[]; checks?: string[] };
async function structure(c: Connection, table: string) {
  const data = await read<Result>(c, table, "describe");
  const meta = await read<Meta>(c, table, "metadata");
  if (!data.definitions || !data.schemaVersion) throw Error("无法核对表定义");
  return { defs: data.definitions, version: data.schemaVersion, meta };
}
const summary = (f?: Definition) =>
  f
    ? [
        describe(f),
        f.nullable ? "NULL" : "NOT NULL",
        f.primary ? "主键" : "",
        isSensitiveName(f.name) ? "******" : defaultLabel(f),
        f.comment,
      ].join(" ")
    : "缺失";
async function schemaDiff() {
  const [left, right] = await Promise.all([
    structure(props.source, props.left),
    structure(props.target, props.right),
  ]);
  schemaVersion.value = right.version;
  const result: Diff[] = [];
  const dst = new Map(right.defs.map((f) => [f.name, f]));
  for (const src of left.defs) {
    const old = dst.get(src.name);
    dst.delete(src.name);
    if (
      !changed(old, src) &&
      old?.primary === src.primary &&
      old.suffix === src.suffix
    )
      continue;
    const ok = !(
      src.locked ||
      old?.locked ||
      src.defaultMode === "special" ||
      isSensitiveName(src.name) ||
      src.primary !== !!old?.primary ||
      src.suffix !== (old?.suffix || "")
    );
    result.push({
      title: src.name,
      detail: summary(old) + " → " + summary(src),
      type: ok ? "schema" : "readonly",
      edit: ok ? patch(src, old?.name || "") : undefined,
    });
  }
  for (const old of dst.values())
    result.push({
      title: old.name,
      detail: "仅目标存在 · " + summary(old),
      type: "readonly",
    });
  for (const key of ["indexes", "references", "checks"] as const) {
    const l = new Set(left.meta[key] || []),
      r = new Set(right.meta[key] || []);
    for (const item of new Set([...l, ...r]))
      if (l.has(item) !== r.has(item))
        result.push({
          title: { indexes: "索引", references: "外键", checks: "检查约束" }[
            key
          ],
          detail: (l.has(item) ? "仅源端 · " : "仅目标 · ") + item,
          type: "readonly",
        });
  }
  return result;
}
async function collect(c: Connection, table: string) {
  const records = new Map<
    string,
    {
      values: Record<string, string | null>;
      keys: Record<string, string>;
      version: string;
    }
  >();
  let fields: NonNullable<Result["fields"]> = [],
    bytes = 0;
  for (let page = 1; page <= 20; page++) {
    const r = await read<Result>(c, table, "browse", page);
    if (
      !r.stable ||
      !r.fields ||
      r.object !== table ||
      !r.fields.some((f) => f.primary) ||
      r.fields.some((f, i) => f.name !== r.columns[i]) ||
      (page > 1 && JSON.stringify(fields) !== JSON.stringify(r.fields))
    )
      throw Error("需要稳定主键和一致的表结构");
    fields = r.fields;
    bytes += JSON.stringify(r.rows).length;
    if (bytes > 8000000) throw Error("单表数据超过 800 万字符，请缩小范围");
    const safe = displayResult(r);
    for (const [i, row] of safe.rows.entries()) {
      if (
        row.some(
          (v, j) =>
            v !== r.rows[i][j] ||
            v?.includes("****") ||
            isSensitiveName(r.columns[j]),
        )
      )
        throw Error("含敏感或掩码字段，无法准确比较");
      const values = Object.fromEntries(r.columns.map((k, j) => [k, row[j]]));
      const keys = Object.fromEntries(
        fields.filter((f) => f.primary).map((f) => [f.name, values[f.name]!]),
      );
      const id = JSON.stringify(keys);
      if (records.has(id) || Object.values(keys).some((v) => v === null))
        throw Error("主键缺失或重复，请重新对比");
      records.set(id, { values, keys, version: r.versions?.[i] || "" });
    }
    if (!r.more) return { records, fields };
  }
  throw Error("单表超过 1 万行，未生成不完整对比");
}
async function dataDiff() {
  const [a, b] = await Promise.all([
    collect(props.source, props.left),
    collect(props.target, props.right),
  ]);
  const signature = (x: typeof a) =>
    x.fields.map((f) => [f.name, f.type, f.primary]);
  if (JSON.stringify(signature(a)) !== JSON.stringify(signature(b)))
    throw Error("请先核对两表的列顺序、类型与主键");
  const result: Diff[] = [];
  for (const [title, row] of a.records) {
    const old = b.records.get(title);
    b.records.delete(title);
    if (!old) {
      result.push({
        title,
        detail: "目标缺少 · " + JSON.stringify(row.values),
        type: b.fields.some((f) => f.generated) ? "readonly" : "insert",
        values: row.values,
      });
      continue;
    }
    const fields = b.fields.filter(
      (f) => old.values[f.name] !== row.values[f.name],
    );
    if (!fields.length) continue;
    const cells = fields.map((f) => ({
      column: f.name,
      keys: old.keys,
      version: old.version,
      old: old.values[f.name],
      value: row.values[f.name],
    }));
    result.push({
      title,
      type:
        old.version && fields.every((f) => f.editable) ? "batch" : "readonly",
      cells,
      detail: cells
        .map(
          (c) =>
            c.column +
            "  " +
            JSON.stringify(c.old) +
            " → " +
            JSON.stringify(c.value),
        )
        .join("\n"),
    });
  }
  for (const title of b.records.keys())
    result.push({ title, detail: "仅目标存在 · 保留", type: "readonly" });
  return result;
}
const limit = ref(100);
async function compare(kind: string) {
  if (pending.value) return;
  discard();
  visible.value = true;
  mode.value = kind;
  pending.value = true;
  rows.value = [];
  chosen.value = [];
  error.value = "";
  limit.value = 100;
  try {
    if (props.source.profile.kind !== props.target.profile.kind)
      throw Error("请选择同类数据库");
    rows.value = await (kind === "结构" ? schemaDiff() : dataDiff());
  } catch (e) {
    error.value = String(e);
  } finally {
    pending.value = false;
  }
}
async function plan() {
  const items = selected.value;
  if (!items.length || pending.value) return;
  pending.value = true;
  error.value = "";
  try {
    const kind = items[0].type;
    const cells = items.flatMap((r) => r.cells || []);
    if (items.length > 100 || cells.length > 100)
      throw Error("每批最多 100 行或 100 个单元格");
    const change = {
      table: props.right,
      column: items.length + " 项",
      kind,
      ...(kind === "schema"
        ? { version: schemaVersion.value, edits: items.map((r) => r.edit) }
        : kind === "batch"
          ? { cells: cells.map(({ old, ...c }) => c) }
          : { records: items.map((r) => ({ values: r.values })) }),
    };
    const result = await api<{ token: string; sql: string; old?: unknown[] }>(
      "edit_preview",
      { id: props.target.id, change },
    );
    preview.value = result;
    if (
      !alive ||
      (kind === "batch" && cells.some((c, i) => c.old !== result.old?.[i]))
    ) {
      discard();
      throw Error("目标已变化，请重新对比");
    }
  } catch (e) {
    error.value = String(e);
  } finally {
    pending.value = false;
  }
}
function apply() {
  if (!preview.value || pending.value) return;
  const token = preview.value.token;
  Modal.confirm({
    title: "再次确认同步至目标库",
    content:
      title.value +
      " · " +
      chosen.value.length +
      " 项。按当前对比快照写入，新增行和新增列不能自动移除。",
    okText: "确认同步",
    cancelText: "取消",
    async onOk() {
      if (!alive || token !== preview.value?.token) return;
      pending.value = true;
      try {
        await api("edit_apply", { token, password: password.value });
        ws.invalidate(props.target.id, props.right);
        visible.value = false;
        message.success("目标表已更新，请重新对比");
      } catch (e) {
        error.value = String(e);
      } finally {
        discard();
        pending.value = false;
      }
    },
  });
}
</script>
<template>
  <div class="op-line">
    <a-button :disabled="pending" @click="compare('结构')">结构对比</a-button>
    <a-button :disabled="pending" @click="compare('数据')"
      >按主键对比数据</a-button
    >
  </div>
  <a-modal
    :open="visible"
    :width="840"
    :title="mode + '对比'"
    :closable="!pending"
    :mask-closable="false"
    :keyboard="!pending"
    @cancel="
      visible = false;
      discard();
    "
  >
    <p>{{ mask(title) }}</p>
    <p>
      同名字段按源端同步到目标。仅目标存在的对象保留，新增和更新分批处理。对比期间请避免并发写入。
    </p>
    <p v-if="error" role="alert">{{ mask(error) }}</p>
    <p v-else-if="pending">正在核对…</p>
    <template v-if="preview">
      <pre>{{ mask(preview.sql) }}</pre>
      <a-input-password v-model:value="password" placeholder="目标连接密码"
    /></template>
    <div v-else class="changes">
      <label v-for="(r, i) in rows.slice(0, limit)" :key="i">
        <input
          type="checkbox"
          v-model="chosen"
          :value="i"
          :disabled="
            pending ||
            r.type === 'readonly' ||
            (!!selected.length && selected[0].type !== r.type)
          "
        />
        <b
          >{{ mask(r.title) }} ·
          {{
            {
              schema: "字段",
              insert: "新增",
              batch: "修改",
              readonly: "仅核对",
            }[r.type]
          }}</b
        >
        <span>{{ mask(r.detail) }}</span></label
      >
      <a-button v-if="limit < rows.length" @click="limit += 100"
        >加载更多</a-button
      >
      <p v-if="!pending && !error && !rows.length">未发现差异</p>
    </div>
    <template #footer>
      <span>{{ rows.length }} 项差异 · 已选 {{ chosen.length }} 项 </span>
      <a-button v-if="preview" :disabled="pending" @click="discard"
        >返回</a-button
      >
      <a-button
        type="primary"
        :loading="pending"
        :disabled="preview ? !password : !chosen.length"
        @click="preview ? apply() : plan()"
        >{{ preview ? "验证并同步" : "预览 SQL" }}</a-button
      >
    </template></a-modal
  >
</template>
<style scoped>
.changes,
pre {
  max-height: 48vh;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
label {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: var(--pad);
  padding: var(--pad);
  border-bottom: 1px solid var(--line);
}
label span {
  grid-column: 2;
}
</style>
