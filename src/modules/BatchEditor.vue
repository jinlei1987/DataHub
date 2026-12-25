<script setup lang="ts">
import { computed, ref, watch, onBeforeUnmount, nextTick } from "vue";
import {
  Modal as AModal,
  InputPassword as AInputPassword,
  message,
} from "ant-design-vue";
import { useWorkspace } from "../stores/workspace";
import { api, names, targetLabel } from "../api/client";
import TableImport from "./table-import.vue";
import { parseTsv } from "../api/sql";
import { mask } from "../api/privacy";
import { copyText } from "../api/clipboard";
const ws = useWorkspace(),
  r = computed(() => ws.tab?.result);
const props = defineProps<{ ids: number[]; cols: number[] }>();
type Entry = {
  index: number;
  defaults: Set<number>;
  values: (string | null)[];
  original: (string | null)[];
  keys: Record<string, string>;
};
const draft = ref<Entry[]>([]),
  password = ref(""),
  open = ref(false),
  busy = ref(false),
  problem = ref(""),
  preview = ref(""),
  token = ref(""),
  adding = ref(false),
  deleting = ref(false),
  sheet = ref<HTMLElement>();
const fields = computed(() => r.value?.fields ?? []);
function allowed(row: Entry, j: number, insert = adding.value) {
  const f = fields.value[j];
  return (
    !!f &&
    (insert || !row.original[j]?.includes("****")) &&
    (insert
      ? (r.value?.insertable?.includes(f.name) ?? !f.generated) &&
        !/password|passwd|passphrase|api_?key|private_?key|secret|token|credential|密码|密钥|口令|身份证|手机号/i.test(
          f.name,
        )
      : f.editable)
  );
}
function blank(): Entry {
  const values = fields.value.map(() => null);
  return {
    index: -1,
    keys: {},
    original: [...values],
    values,
    defaults: new Set(values.keys()),
  };
}
function setCell(row: Entry, j: number, v: string | null) {
  row.defaults.delete(j);
  row.values[j] = v;
}
function resetCell(row: Entry, j: number) {
  if (adding.value) row.defaults.add(j);
  row.values[j] = adding.value ? null : row.original[j];
}
function show(
  mode = "edit",
  index = props.ids[0],
  column = props.cols[0],
  selected: number[] = [index],
) {
  if (
    open.value ||
    busy.value ||
    ws.tab?.view !== "data" ||
    ws.tab.object !== r.value?.object
  )
    return;
  pendingRows.value = [];
  totalImport.value = 0;
  if (selected.length > 100 && mode !== "edit") {
    message.warning("单次最多 100 行");
    return;
  }
  if (!r.value?.versions || !ws.canDesign || !fields.value.length) return;
  adding.value = mode === "new" || mode === "copy";
  deleting.value = mode === "deleteRows";
  problem.value = "";
  const ids = mode === "edit" ? props.ids : mode === "new" ? [-1] : selected;
  if (!ids.length) return;
  draft.value = ids.map((i) => {
    const original = r.value!.rows[i] ?? fields.value.map(() => null);
    const keys = Object.fromEntries(
      fields.value.flatMap((f, j) =>
        f.primary ? [[f.name, original[j] ?? ""]] : [],
      ),
    );
    const row: Entry = {
      index: i,
      keys,
      original,
      values: [...original],
      defaults: new Set(),
    };
    if (mode === "new") return blank();
    if (mode === "copy")
      original.forEach((v, j) => {
        if (
          fields.value[j].primary ||
          !allowed(row, j) ||
          v?.includes("****") ||
          (v && mask(v) !== v)
        )
          resetCell(row, j);
      });
    return row;
  });
  open.value = true;
  if (deleting.value) return;
  void nextTick(() => {
    const row = draft.value.findIndex((r) => r.index === index);
    const input =
      sheet.value?.querySelector<HTMLInputElement>(
        'input[data-cell="' + row + "-" + column + '"]:enabled',
      ) ?? sheet.value?.querySelector<HTMLInputElement>("input:enabled");
    input?.focus();
    input?.select();
  });
}
const edits = computed(() =>
  draft.value.flatMap((row) =>
    row.values.flatMap((value, j) =>
      value === row.original[j] || !allowed(row, j)
        ? []
        : [
            {
              column: fields.value[j].name,
              value,
              keys: row.keys,
              version: r.value?.versions?.[row.index],
              old: row.original[j],
            },
          ],
    ),
  ),
);
function navigate(e: KeyboardEvent, row: Entry, j: number) {
  if (e.key === "Escape") {
    e.stopPropagation();
    e.preventDefault();
    resetCell(row, j);
    return;
  }
  if (e.key !== "Enter" && e.key !== "Tab") return;
  const all = Array.from(
    sheet.value?.querySelectorAll<HTMLInputElement>("input:enabled") || [],
  );
  const idx = all.indexOf(e.target as HTMLInputElement);
  const target = all[idx + (e.shiftKey ? -1 : 1)];
  if (target) {
    e.preventDefault();
    target.focus();
    target.select();
  }
}
function paste(e: ClipboardEvent, i: number, j: number) {
  const text = e.clipboardData?.getData("text/plain") ?? "";
  if (!/[\t\n]/.test(text)) return;
  e.preventDefault();
  let values: string[][];
  try {
    values = parseTsv(text);
  } catch (e) {
    message.error(String(e));
    return;
  }
  const rows = draft.value.slice();
  if (adding.value && !totalImport.value && i + values.length <= 100)
    while (rows.length < i + values.length) rows.push(blank());
  for (const [y, row] of values.entries())
    for (const [x, value] of row.entries()) {
      const dst = rows[i + y],
        col = j + x;
      if (
        !dst ||
        !allowed(dst, col) ||
        (value !== "\\N" &&
          /^(integer|smallint|bigint|int|tinyint|mediumint)$/i.test(
            fields.value[col].base,
          ) &&
          !/^[-+]?\d+$/.test(value)) ||
        (value !== "\\N" &&
          /^(decimal|numeric)$/i.test(fields.value[col].base) &&
          !/^[-+]?\d+(?:\.\d+)?$/.test(value)) ||
        mask(value) !== value ||
        value.includes("****") ||
        (value === "\\N" && !fields.value[col].nullable)
      ) {
        message.error("粘贴范围越界、涉及只读字段或不允许的值，未修改草稿");
        return;
      }
    }
  draft.value = rows;
  values.forEach((a, y) =>
    a.forEach((v, x) =>
      setCell(
        draft.value[i + y],
        j + x,
        v === "\\N" ? null : v.startsWith("\\\\") ? v.slice(1) : v,
      ),
    ),
  );
}
function release() {
  if (token.value)
    void api("edit_discard", { token: token.value }).catch(() => {});
  preview.value = token.value = password.value = "";
}

// 草稿只属于打开时的标签和结果集，重新加载后不能复用之前的行号。
watch([() => ws.tab, r], () => {
  if (!open.value) return;
  release();
  pendingRows.value = [];
  totalImport.value = 0;
  open.value = false;
  draft.value = [];
  message.warning("表数据已切换，请重新选择记录");
});
onBeforeUnmount(() => {
  ws.pendingModal = false;
  release();
});
function valuesOf(row: Entry) {
  return Object.fromEntries(
    fields.value.flatMap((f, j) =>
      allowed(row, j) && !row.defaults.has(j) ? [[f.name, row.values[j]]] : [],
    ),
  );
}
function records() {
  return draft.value.map((row) => {
    if (deleting.value)
      return { values: row.keys, version: r.value?.versions?.[row.index] };
    const values = valuesOf(row);
    if (!Object.keys(values).length) throw Error("每一行至少填写一个字段");
    return { values };
  });
}
async function copyInsert() {
  try {
    const q =
      ws.current.profile.kind === "mysql" ? String.fromCharCode(96) : '"';
    const quote = (s: string) => q + s.replaceAll(q, q + q) + q;
    const sql = records().map(({ values }) => {
      const columns = Object.keys(values);
      const text = Object.values(values).map((v) => {
        if (v === null) return "NULL";
        if (
          typeof v !== "string" ||
          mask(v) !== v ||
          v.includes("****") ||
          v.includes("\\") ||
          v.includes("\0")
        )
          throw Error("存在敏感值或特殊转义");
        return "'" + v.replaceAll("'", "''") + "'";
      });
      return (
        "INSERT INTO " +
        ws.tab!.object!.split(".").map(quote).join(".") +
        " (" +
        columns.map(quote).join(", ") +
        ") VALUES (" +
        text.join(", ") +
        ");"
      );
    });
    await copyText(sql.join("\n"));
  } catch (e) {
    problem.value = String(e);
  }
}
const pendingRows = ref<Map<string, string | null>[][]>([]);
const completed = ref(0),
  totalImport = ref(0);
function close() {
  if (busy.value) return;
  if (preview.value) {
    release();
    return;
  }
  const partial = totalImport.value && completed.value;
  pendingRows.value = [];
  totalImport.value = 0;
  open.value = false;
  draft.value = [];
  if (partial && ws.tab) {
    ws.invalidate(ws.tab.id, ws.tab.object);
    void ws.refresh();
    message.info("已提交 " + partial + " 行，剩余批次已取消");
  }
}
async function submit() {
  const tab = ws.tab;
  if (!tab || !r.value || busy.value) return;
  busy.value = true;
  problem.value = "";
  try {
    if (!ws.canDesign || tab.object !== r.value.object)
      throw Error("表数据已变化，请重新打开");
    if (!token.value) {
      const cells = edits.value.map(({ old, ...cell }) => cell);
      const plan = await api<{
        sql: string;
        token: string;
        old: (string | null)[];
      }>("edit_preview", {
        id: tab.id,
        change:
          adding.value || deleting.value
            ? {
                kind: deleting.value ? "deleteRows" : "insert",
                table: tab.object,
                column: "",
                records: records(),
              }
            : {
                kind: "batch",
                table: tab.object,
                column: cells.length + " 个单元格",
                cells,
              },
      });
      token.value = plan.token;
      if (!open.value || ws.tab !== tab) {
        release();
        return;
      }
      if (
        !adding.value &&
        !deleting.value &&
        plan.old.some((x, i) => edits.value[i]?.old !== x)
      )
        throw Error("原行已变化，请重新加载");
      preview.value = plan.sql;
      return;
    }
    await api("edit_apply", { token: token.value, password: password.value });
    token.value = "";
    release();
    if (
      adding.value &&
      pendingRows.value.length &&
      ws.tab === tab &&
      open.value
    ) {
      completed.value += draft.value.length;
      populate(pendingRows.value.shift()!);
      message.success("上一批已提交，继续核对下一批");
      return;
    }
    pendingRows.value = [];
    totalImport.value = 0;
    open.value = false;
    draft.value = [];
    ws.invalidate(tab.id, tab.object);
    if (ws.tab === tab) await ws.refresh();
    message.success(
      deleting.value
        ? "已删除，原记录可在回收站恢复，保留 7 天"
        : adding.value
          ? "新增已提交，已刷新表数据"
          : "整批已提交，原值保留 7 天",
    );
  } catch (e) {
    problem.value = String(e);
    release();
  } finally {
    password.value = "";
    busy.value = false;
  }
}
const importing = ref(false);
watch(
  [open, importing],
  ([editing, reading]) => (ws.pendingModal = editing || reading),
);
const destinations = computed(() => {
  const row = blank();
  return fields.value.filter((_, j) => allowed(row, j, true));
});
function importRows(rows: Map<string, string | null>[]) {
  importing.value = false;
  show("new");
  if (!open.value) return;
  pendingRows.value = [];
  completed.value = 0;
  totalImport.value = rows.length;
  let batch: typeof rows = [],
    bytes = 0;
  for (const row of rows) {
    const n =
      new TextEncoder().encode(JSON.stringify(Object.fromEntries(row))).length +
      32;
    if (batch.length && (batch.length === 100 || bytes + n > 950000)) {
      pendingRows.value.push(batch);
      batch = [];
      bytes = 0;
    }
    batch.push(row);
    bytes += n;
  }
  pendingRows.value.push(batch);
  populate(pendingRows.value.shift()!);
}
function populate(rows: Map<string, string | null>[]) {
  draft.value = rows.map((values) => {
    const row = blank();
    fields.value.forEach((f, j) => {
      if (allowed(row, j) && values.has(f.name))
        setCell(row, j, values.get(f.name)!);
    });
    row.original = [...row.values];
    return row;
  });
}
watch([() => ws.tab, r], () => (importing.value = false));
defineExpose({ show, importFile: () => (importing.value = true) });
</script>
<template>
  <TableImport
    v-if="importing"
    :fields="destinations"
    :target="ws.connectionName(ws.tab!.id) + ' / ' + ws.tab?.object"
    @close="importing = false"
    @accept="importRows"
  />
  <a-modal
    :open="open"
    :width="960"
    :title="
      (deleting ? '删除记录' : adding ? '新增记录' : '批量编辑') +
      ' · ' +
      ws.current.profile.name +
      ' / ' +
      ws.tab?.object
    "
    :mask-closable="false"
    :closable="!busy"
    :keyboard="!busy"
    :confirm-loading="busy"
    :ok-button-props="{
      disabled: preview
        ? !password.trim()
        : !adding && !deleting && (!edits.length || edits.length > 100),
      danger: deleting,
    }"
    :ok-text="
      preview
        ? deleting
          ? '验证密码并删除'
          : '验证密码并整批提交'
        : deleting
          ? '核对删除范围'
          : '预览 SQL'
    "
    :cancel-text="preview ? '返回修改' : '放弃草稿'"
    @ok="submit"
    @cancel="close"
  >
    <p class="target">
      {{ names[ws.current.profile.env] }} ·
      {{ mask(targetLabel(ws.current.profile)) }} /
      {{ mask(ws.current.profile.database) }}
    </p>
    <p v-if="totalImport">
      已提交 {{ completed }} / {{ totalImport }} 行 · 剩余
      {{ pendingRows.length + 1 }}
      批。各批独立提交，数据库主键冲突会回滚当前批，取消不撤销已提交批次。
    </p>
    <p v-if="deleting" class="failure">
      将从原表删除 {{ draft.length }} 行。提交前加密备份，7
      天内可从回收站恢复。主键冲突时不覆盖。
    </p>
    <template v-else-if="adding">
      <p>
        新增 {{ draft.length }} 行 · 支持粘贴多行，未填使用默认值，\N 表示
        NULL。冲突整批回滚，提交后不自动删行。
      </p>
      <div v-if="!preview" class="draft-tools">
        <button
          v-if="!totalImport"
          :disabled="busy || draft.length >= 100"
          @click="draft.push(blank())"
        >
          ＋ 添加一行
        </button>
        <button :disabled="busy" @click="copyInsert">复制 INSERT</button>
      </div>
    </template>
    <p v-else>
      {{ edits.length }} / 100 个单元格 ·
      支持从表格粘贴，遇到冲突整批回滚。提交前备份，保留 7 天。
    </p>
    <div v-if="deleting || (adding && preview)" class="sheet review">
      <table>
        <thead>
          <tr>
            <th>行</th>
            <th v-for="f in fields" :key="f.name">
              {{ f.name }} <small v-if="f.primary">主键</small>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="(row, i) in draft" :key="i">
            <td>{{ i + 1 }}</td>
            <td v-for="(value, j) in row.values" :key="j">
              <i v-if="row.defaults.has(j)">默认</i>
              <i v-else-if="value === null">NULL</i>
              <i v-else-if="value === ''">空字符串</i>
              <span v-else>{{ mask(value) }}</span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div class="sheet" ref="sheet" v-if="!preview && !deleting">
      <table>
        <thead>
          <tr>
            <th>行操作</th>
            <th v-for="f in fields" :key="f.name">
              {{ f.name }} · {{ f.type }}
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="(row, i) in draft" :key="i">
            <td>
              <button
                :disabled="busy"
                @click="
                  draft.length > 1 ? draft.splice(i, 1) : (draft[0] = blank())
                "
                v-if="adding && !totalImport"
              >
                {{ draft.length > 1 ? "移除" : "清空" }}第 {{ i + 1 }} 行
              </button>
              <button
                :disabled="busy"
                @click="row.values = [...row.original]"
                v-else-if="!adding"
              >
                撤销此行
              </button>
              <span v-else>第 {{ completed + i + 1 }} 行</span>
            </td>
            <td
              v-for="(f, j) in fields"
              :key="j"
              :class="{
                changed: adding
                  ? !row.defaults.has(j)
                  : row.values[j] !== row.original[j],
              }"
            >
              <input
                :type="f.base === 'date' ? 'date' : 'text'"
                :data-cell="i + '-' + j"
                @keydown="navigate($event, row, j)"
                :aria-label="f.name + ' ' + (i + 1)"
                :value="row.values[j] ?? ''"
                :placeholder="
                  row.defaults.has(j)
                    ? '默认'
                    : row.values[j] === null
                      ? 'NULL'
                      : row.values[j] === ''
                        ? '空字符串'
                        : ''
                "
                :disabled="busy || !allowed(row, j)"
                @paste="paste($event, i, j)"
                @input="
                  setCell(row, j, ($event.target as HTMLInputElement).value)
                "
              />
              <div v-if="allowed(row, j)" class="cell-actions">
                <button
                  v-if="f.nullable"
                  :disabled="busy"
                  @click="setCell(row, j, null)"
                >
                  NULL
                </button>
                <button
                  v-if="adding"
                  :disabled="busy"
                  @click="resetCell(row, j)"
                >
                  默认
                </button>
                <button
                  v-if="
                    adding && /text|varchar|character varying/i.test(f.base)
                  "
                  :disabled="busy"
                  @click="setCell(row, j, '')"
                >
                  空串
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <template v-if="preview"
      ><div class="sheet">
        <p v-for="(c, i) in adding || deleting ? [] : edits" :key="i">
          {{ mask(JSON.stringify(c.keys)) }} · {{ c.column }}　{{
            mask(JSON.stringify(c.old))
          }}
          → {{ mask(JSON.stringify(c.value)) }}
        </p>
        <pre>{{ preview }}</pre>
      </div>
      <a-input-password
        :disabled="busy"
        v-model:value="password"
        placeholder="当前连接密码"
        autocomplete="new-password"
    /></template>
    <p class="failure" v-if="problem">{{ problem }}</p>
  </a-modal>
</template>
<style scoped>
.target {
  color: var(--secondary);
  overflow-wrap: anywhere;
}
.draft-tools {
  display: flex;
  gap: var(--lg);
  margin-block: var(--gap);
}
.sheet p,
.sheet pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
button:disabled {
  color: var(--subtle);
}

.sheet {
  overflow: auto;
  max-height: 52vh;
  margin-block: var(--pad);
}
table {
  min-width: 100%;
  border-collapse: collapse;
  white-space: nowrap;
  font-size: var(--small);
}
td,
th {
  border: 1px solid var(--line);
  padding: var(--sm);
}
th {
  background: var(--wash);
  position: sticky;
  top: 0;
  text-align: left;
}
input {
  background: transparent;
  border: 0;
  color: var(--ink);
  padding: var(--gap);
  width: 100%;
  min-width: calc(var(--lg) * 9);
  border-radius: var(--sm);
}
input:disabled {
  color: var(--secondary);
}
.changed {
  background: var(--tint);
}
button {
  color: var(--accent);
}
.cell-actions {
  display: flex;
  gap: var(--gap);
}
.cell-actions button {
  display: inline-flex;
  padding: var(--sm) var(--gap);
  border-radius: var(--sm);
}
.cell-actions button:hover {
  background: var(--hover);
}
.review td,
.review th {
  padding: var(--gap) var(--pad);
}
.review td {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  min-width: var(--head);
  max-width: var(--title-compact);
}
.review i,
.review small {
  font-style: normal;
  color: var(--secondary);
}
.review small {
  margin-left: var(--sm);
}
.sheet pre {
  background: var(--wash);
  padding: var(--pad);
  border-radius: var(--radius);
  margin: 0;
}
</style>
