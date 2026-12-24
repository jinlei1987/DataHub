<script setup lang="ts">
import { computed, ref, watch, onBeforeUnmount, nextTick } from "vue";
import {
  Modal as AModal,
  InputPassword as AInputPassword,
  message,
} from "ant-design-vue";
import { useWorkspace } from "../stores/workspace";
import { api } from "../api/client";
import { parseTsv } from "../api/sql";
import { mask } from "../api/privacy";
import { copyText } from "../api/clipboard";
const ws = useWorkspace(),
  r = computed(() => ws.tab?.result);
const props = defineProps<{ ids: number[]; cols: number[] }>();
type Entry = {
  index: number;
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
  sheet = ref<HTMLElement>();
const fields = computed(() => r.value?.fields ?? []);
function allowed(row: Entry, j: number) {
  const f = fields.value[j];
  return (
    !!f &&
    !row.original[j]?.includes("****") &&
    (adding.value
      ? !f.generated &&
        !/password|passwd|passphrase|api_?key|private_?key|secret|token|credential|密码|密钥|口令|身份证|手机号/i.test(
          f.name,
        )
      : f.editable)
  );
}
function show(mode = "edit", index = props.ids[0], column = props.cols[0]) {
  if (!r.value?.versions || !ws.canDesign || !fields.value.length) return;
  adding.value = mode !== "edit";
  problem.value = "";
  const ids = adding.value ? [index] : props.ids;
  draft.value = ids.map((i) => {
    const original = r.value!.rows[i] ?? fields.value.map(() => null);
    const keys = Object.fromEntries(
      fields.value.flatMap((f, j) =>
        f.primary ? [[f.name, original[j] ?? ""]] : [],
      ),
    );
    return {
      index: i,
      keys,
      original,
      values: original.map((v, j) =>
        adding.value &&
        (mode === "new" ||
          fields.value[j].primary ||
          fields.value[j].generated ||
          v?.includes("****"))
          ? null
          : v,
      ),
    };
  });
  open.value = true;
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
    row.values[j] = adding.value ? null : row.original[j];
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
  for (const [y, row] of values.entries())
    for (const [x, value] of row.entries()) {
      const dst = draft.value[i + y],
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
  values.forEach((a, y) =>
    a.forEach(
      (v, x) =>
        (draft.value[i + y].values[j + x] =
          v === "\\N" ? null : v.startsWith("\\\\") ? v.slice(1) : v),
    ),
  );
}
function release() {
  if (token.value)
    void api("edit_discard", { token: token.value }).catch(() => {});
  preview.value = token.value = password.value = "";
}
watch(open, (v) => (ws.pendingModal = v));
onBeforeUnmount(() => {
  ws.pendingModal = false;
  release();
});
function insert() {
  const q = ws.current.profile.kind === "mysql" ? String.fromCharCode(96) : '"';
  const quote = (s: string) => q + s.replaceAll(q, q + q) + q;
  const row = draft.value[0];
  const cols = fields.value
    .map((f, j) => j)
    .filter((j) => allowed(row, j) && row.values[j] !== null);
  if (!cols.length) throw Error("请至少填写一个字段");
  const values = cols.map((j) => {
    const v = row.values[j]!;
    if (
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
    cols.map((j) => quote(fields.value[j].name)).join(", ") +
    ") VALUES (" +
    values.join(", ") +
    ");"
  );
}
function close() {
  if (busy.value) return;
  if (preview.value) {
    release();
    return;
  }
  open.value = false;
  draft.value = [];
}
async function submit() {
  const tab = ws.tab;
  if (!tab || !r.value || busy.value) return;
  busy.value = true;
  problem.value = "";
  try {
    if (adding.value) {
      if (preview.value) await copyText(preview.value);
      else preview.value = insert();
      return;
    }
    if (!token.value) {
      const cells = edits.value.map(({ old, ...cell }) => cell);
      const plan = await api<{
        sql: string;
        token: string;
        old: (string | null)[];
      }>("edit_preview", {
        id: tab.id,
        change: {
          kind: "batch",
          table: tab.object,
          column: cells.length + " 个单元格",
          cells,
        },
      });
      token.value = plan.token;
      if (plan.old.some((x, i) => edits.value[i]?.old !== x))
        throw Error("原行已变化，请重新加载");
      preview.value = plan.sql;
      return;
    }
    await api("edit_apply", { token: token.value, password: password.value });
    token.value = "";
    release();
    open.value = false;
    draft.value = [];
    ws.invalidate(tab.id, tab.object);
    await ws.refresh();
    message.success("整批已提交，原值保留 7 天");
  } catch (e) {
    problem.value = String(e);
    release();
  } finally {
    password.value = "";
    busy.value = false;
  }
}
defineExpose({ show });
</script>
<template>
  <a-modal
    :open="open"
    :width="960"
    :title="
      (adding ? '新增记录 · 生成 SQL' : '批量编辑') +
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
      disabled:
        !adding && (preview ? !password : !edits.length || edits.length > 100),
    }"
    :ok-text="
      preview ? (adding ? '复制 SQL' : '验证密码并整批提交') : '预览 SQL'
    "
    :cancel-text="preview ? '返回修改' : '放弃草稿'"
    @ok="submit"
    @cancel="close"
  >
    <p v-if="adding">
      未填写的字段使用数据库默认值。无法保证新增行可安全撤回，仅生成 SQL。
    </p>
    <p v-else>
      {{ edits.length }} / 100 个单元格 ·
      支持从表格粘贴，遇到冲突整批回滚。提交前备份，保留 7 天。
    </p>
    <div class="sheet" ref="sheet" v-if="!preview">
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
              <button @click="row.values = [...row.original]" v-if="!adding">
                撤销此行
              </button>
            </td>
            <td
              v-for="(f, j) in fields"
              :key="j"
              :class="{ changed: row.values[j] !== row.original[j] }"
            >
              <input
                :type="f.base === 'date' ? 'date' : 'text'"
                :data-cell="i + '-' + j"
                @keydown="navigate($event, row, j)"
                :aria-label="f.name + ' ' + (i + 1)"
                :value="row.values[j] ?? ''"
                :placeholder="
                  row.values[j] === null ? (adding ? '默认' : 'NULL') : ''
                "
                :disabled="busy || !allowed(row, j)"
                @paste="paste($event, i, j)"
                @input="
                  row.values[j] = ($event.target as HTMLInputElement).value
                "
              />
              <button
                v-if="allowed(row, j) && (f.nullable || adding)"
                @click="row.values[j] = null"
              >
                {{ adding ? "默认" : "NULL" }}
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <template v-else
      ><div class="sheet">
        <p v-for="(c, i) in adding ? [] : edits" :key="i">
          {{ mask(JSON.stringify(c.keys)) }} · {{ c.column }}　{{
            mask(JSON.stringify(c.old))
          }}
          → {{ mask(JSON.stringify(c.value)) }}
        </p>
        <pre>{{ preview }}</pre>
      </div>
      <a-input-password
        v-if="!adding"
        v-model:value="password"
        placeholder="当前连接密码"
        autocomplete="new-password"
    /></template>
    <p class="failure" v-if="problem">{{ problem }}</p>
  </a-modal>
</template>
<style scoped>
.sheet {
  overflow: auto;
  max-height: 52vh;
  margin-block: var(--pad);
}
table {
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
  width: calc(var(--lg) * 9);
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
</style>
