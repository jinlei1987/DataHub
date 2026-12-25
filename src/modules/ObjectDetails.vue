<script setup lang="ts">
import { ref, computed, watch, onBeforeUnmount } from "vue";
import {
  Drawer as ADrawer,
  Modal as AModal,
  InputPassword as AInputPassword,
  message,
} from "ant-design-vue";
import {
  api,
  names,
  targetLabel,
  type Connection,
  type Field,
} from "../api/client";
import { mask } from "../api/privacy";
import {
  automatic,
  createDraft,
  fieldTypes,
  newField,
  typeChanged,
  valid,
} from "./create-table";
import { copyText } from "../api/clipboard";
import { useWorkspace } from "../stores/workspace";
const ws = useWorkspace();
interface Meta {
  related?: string[];
  indexes: string[];
  references: string[];
  ddl: string;
  fields: Field[];
  checks?: string[];
  options?: string[];
}
const conn = ref<Connection>(),
  name = ref(""),
  opened = ref(false),
  pending = ref(false),
  error = ref(""),
  meta = ref<Meta>();
const tableNote = ref("");
const section = ref("字段");
const mysql = computed(() => conn.value?.profile.kind === "mysql");
function quote(s: string) {
  const q = mysql.value ? String.fromCharCode(96) : '"';
  return q + s.replaceAll(q, q + q) + q;
}
const object = computed(() => name.value.split(".").map(quote).join("."));
const select = computed(
  () =>
    "SELECT " +
    (meta.value?.fields.map((f) => quote(f.name)).join(", ") || "*") +
    "\nFROM " +
    object.value +
    "\nLIMIT 100;",
);
let epoch = 0;
async function show(c: Connection, o: string, action = "字段") {
  if (busy.value) return;
  discard();
  tableNote.value = "";
  namespace.value = c.profile.schema || ws.catalogs[c.id]?.schema || "public";
  bound.value = "0";
  comparison.value = ">=";
  const ticket = ++epoch;
  conn.value = c;
  name.value = o;
  pending.value = !!o;
  meta.value = undefined;
  error.value = "";
  section.value = action;
  opened.value = true;
  items.value = [newField("id")];
  operation.value = o ? "索引" : "新建表";
  target.value = "";
  cols.value = [];
  indexName.value = "";
  targets.value = [];
  reference.value = "";
  if (!o) return;
  try {
    const data = await api<Meta>("execute", {
      id: c.id,
      requestId: crypto.randomUUID(),
      action: "metadata",
      text: o,
    });
    if (ticket !== epoch) return;
    meta.value = data;
    if (action === "生成 SELECT") {
      opened.value = false;
      ws.create(c.id, undefined, select.value);
    }
  } catch (e) {
    if (ticket === epoch) error.value = String(e);
  } finally {
    if (ticket === epoch) pending.value = false;
  }
}
defineExpose({ show });
const items = ref([newField("id")]);
const operation = ref("索引"),
  target = ref(""),
  cols = ref<string[]>([]),
  indexName = ref(""),
  targets = ref<string[]>([]),
  reference = ref(""),
  comparison = ref(">="),
  bound = ref("0");
const namespace = ref("public");
const refFields = ref<Field[]>([]);
const refError = ref("");
const busy = ref(false),
  problem = ref(""),
  password = ref("");
const plan = ref<{ token: string; sql: string; table: string }>();
const operations: Record<string, string> = {
  新建表: "create",
  索引: "index",
  唯一约束: "unique",
  主键: "primary",
  外键: "foreign",
  检查约束: "check",
};
const types = computed(() => fieldTypes(mysql.value));
const fullName = computed(
  () =>
    name.value ||
    (mysql.value ? target.value : namespace.value + "." + target.value),
);
const isTable = computed(
  () => !!conn.value && ws.objectKind(conn.value.id, name.value) === "table",
);
const conflict = computed(
  () =>
    !!name.value &&
    ws.tabs.some(
      (t) =>
        t.id === conn.value?.id &&
        t.object === name.value &&
        t.view === "design" &&
        ws.dirtyTab(t),
    ),
);
const referencedTables = computed(() =>
  conn.value
    ? (ws.catalogs[conn.value.id]?.objects.filter(
        (t) => t !== name.value && ws.objectKind(conn.value!.id, t) === "table",
      ) ?? [])
    : [],
);
const byName = (n: string) => meta.value?.fields.find((f) => f.name === n);
const mode = computed(() => operations[operation.value]);
watch(operation, () => {
  cols.value = [];
  reference.value = "";
  targets.value = [];
  indexName.value = "";
  problem.value = "";
});
watch(
  () => [...cols.value],
  (next, previous) => {
    // 调整复合键顺序时，引用列跟随本地列移动。
    const map = new Map(
      previous.map((column, i) => [column, targets.value[i]]),
    );
    targets.value = next.map((column) => map.get(column) ?? "");
  },
);
watch(reference, async (table, _, onCleanup) => {
  refFields.value = [];
  targets.value = [];
  refError.value = "";
  if (!table || !conn.value) return;
  let cancelled = false;
  onCleanup(() => {
    cancelled = true;
  });
  try {
    const data = await api<Meta>("execute", {
      id: conn.value.id,
      requestId: crypto.randomUUID(),
      action: "metadata",
      text: table,
    });
    if (!cancelled) refFields.value = data.fields;
  } catch (e) {
    if (!cancelled) refError.value = String(e);
  }
});
function discard() {
  const token = plan.value?.token;
  plan.value = undefined;
  password.value = "";
  if (token) void api("edit_discard", { token }).catch(() => {});
}
watch([opened, busy, plan, section], () => {
  if (opened.value)
    ws.pendingModal =
      busy.value || !!plan.value || !name.value || section.value === "新增结构";
});
watch(opened, (v) => {
  if (!v) {
    ws.pendingModal = false;
    epoch++;
    discard();
  }
});
onBeforeUnmount(() => {
  if (opened.value) ws.pendingModal = false;
  epoch++;
  discard();
});
function spec() {
  if (!name.value)
    return {
      operation: "create",
      fields: items.value.map((f) => ({
        ...f,
        nullable: !f.primary && f.nullable,
        length: ["VARCHAR", "DECIMAL"].includes(f.type) ? f.length : null,
        scale: f.type === "DECIMAL" ? f.scale : null,
        defaultValue: f.defaultMode === "constant" ? f.defaultValue : "",
      })),
    };
  return {
    operation: mode.value,
    columns: [...cols.value],
    ...(mode.value === "foreign"
      ? { reference: reference.value, targets: [...targets.value] }
      : {}),
    ...(mode.value === "check"
      ? { comparison: comparison.value, bound: bound.value }
      : {}),
  };
}
async function review() {
  const c = conn.value;
  if (
    !c ||
    busy.value ||
    !mode.value ||
    !ddl.value ||
    conflict.value ||
    plan.value
  )
    return;
  const table = fullName.value;
  const ticket = epoch;
  busy.value = true;
  problem.value = "";
  try {
    const preview = await api<{ token: string; sql: string }>("edit_preview", {
      id: c.id,
      change: {
        kind: "design",
        table,
        column: name.value
          ? operation.value === "主键" && mysql.value
            ? "PRIMARY"
            : indexName.value
          : "",
        design: spec(),
      },
    });
    if (!opened.value || ticket !== epoch) {
      void api("edit_discard", { token: preview.token }).catch(() => {});
      return;
    }
    plan.value = { ...preview, table };
  } catch (e) {
    problem.value = String(e);
  } finally {
    busy.value = false;
  }
}
async function apply() {
  const c = conn.value;
  const saved = plan.value;
  if (!c || !saved || busy.value || !password.value.trim() || conflict.value)
    return;
  busy.value = true;
  problem.value = "";
  try {
    await api("edit_apply", { token: saved.token, password: password.value });
    plan.value = undefined;
    opened.value = false;
    message.success(name.value ? "已新增结构并核对定义" : "表已创建并核对定义");
    if (!name.value) await ws.connect(c);
    else {
      ws.invalidate(c.id, saved.table);
      if (ws.tab?.id === c.id && ws.tab.object === saved.table && ws.tab.stale)
        await ws.refresh();
    }
  } catch (e) {
    problem.value = String(e);
    discard();
  } finally {
    password.value = "";
    busy.value = false;
  }
}
function move(i: number, d: number) {
  const a = items.value;
  if (i + d >= 0 && i + d < a.length) a.splice(i + d, 0, ...a.splice(i, 1));
}
const ddl = computed(() => {
  if (!name.value)
    return createDraft(
      items.value,
      target.value,
      namespace.value,
      mysql.value,
      quote,
    );
  if (operation.value === "表注释") {
    const note = tableNote.value;
    if (
      !note ||
      note.length > 512 ||
      mask(note) !== note ||
      note.includes("\\") ||
      note.includes("\0")
    )
      return "";
    return (
      (mysql.value
        ? "ALTER TABLE " + object.value + " COMMENT = "
        : "COMMENT ON TABLE " + object.value + " IS ") +
      "'" +
      note.replaceAll("'", "''") +
      "';"
    );
  }
  if (
    (!(operation.value === "主键" && mysql.value) && !valid(indexName.value)) ||
    !cols.value.length ||
    meta.value?.indexes.some(
      (s) => s.split(" · ")[0].toLowerCase() === indexName.value.toLowerCase(),
    )
  )
    return "";
  const list = "(" + cols.value.map(quote).join(", ") + ")";
  const alter =
    "ALTER TABLE " +
    object.value +
    " ADD CONSTRAINT " +
    quote(indexName.value) +
    " ";
  switch (operation.value) {
    case "索引":
      return (
        "CREATE INDEX " +
        quote(indexName.value) +
        " ON " +
        object.value +
        " " +
        list +
        ";"
      );
    case "唯一约束":
      return alter + "UNIQUE " + list + ";";
    case "主键":
      return meta.value?.fields.some((f) => f.primary)
        ? ""
        : (mysql.value ? "ALTER TABLE " + object.value + " ADD " : alter) +
            "PRIMARY KEY " +
            list +
            ";";
    case "外键":
      return reference.value &&
        cols.value.every((_, i) =>
          refFields.value.some((f) => f.name === targets.value[i]),
        ) &&
        new Set(targets.value).size === cols.value.length
        ? alter +
            "FOREIGN KEY " +
            list +
            " REFERENCES " +
            reference.value.split(".").map(quote).join(".") +
            " (" +
            targets.value.map(quote).join(", ") +
            ") ON DELETE RESTRICT ON UPDATE RESTRICT;"
        : "";
    case "检查约束":
      return cols.value.length === 1 &&
        mask(bound.value) === bound.value &&
        /^-?\d+(?:\.\d+)?$/.test(bound.value)
        ? alter +
            "CHECK (" +
            quote(cols.value[0]) +
            " " +
            comparison.value +
            " " +
            bound.value +
            ");"
        : "";
  }
  return "";
});
</script>
<template>
  <a-drawer
    v-model:open="opened"
    :title="conn?.profile.name + ' / ' + (name || '新建表')"
    :width="'min(var(--object-drawer), 96vw)'"
    :mask-closable="false"
    :closable="!busy && !plan"
    :keyboard="!busy && !plan"
  >
    <div class="object-panel">
      <div v-if="pending">正在读取结构…</div>
      <div v-else-if="error" class="failure">{{ error }}</div>
      <template v-else>
        <nav v-if="name">
          <button
            v-for="s in [
              '字段',
              '索引',
              '外键',
              '检查约束',
              '表选项',
              'DDL',
              ...(isTable ? ['新增结构'] : []),
            ]"
            :key="s"
            :class="{ on: section === s }"
            :disabled="busy || !!plan"
            @click="section = s"
          >
            {{ s }}
          </button>
        </nav>
        <template v-if="name && section !== '新增结构'">
          <template v-if="section === '字段'"
            ><button @click="copyText(select)">复制 SELECT</button>
            <table>
              <tr v-for="f in meta?.fields" :key="f.name">
                <td>{{ f.name }}</td>
                <td>{{ f.type }}</td>
                <td>{{ f.primary ? "主键" : f.nullable ? "可空" : "非空" }}</td>
                <td>{{ mask(f.comment || "") }}</td>
              </tr>
            </table></template
          >
          <template v-else-if="section === 'DDL'"
            ><button v-if="meta?.ddl" @click="copyText(mask(meta.ddl))">
              复制定义
            </button>
            <pre>{{ mask(meta?.ddl || "当前对象未提供可展示的建表语句") }}</pre>
          </template>
          <template v-else
            ><div v-if="section === '外键'">
              <button
                v-for="rel in meta?.related"
                :key="rel"
                @click="show(conn!, rel)"
              >
                查看 {{ mask(rel) }}
              </button>
            </div>
            <pre>{{
              mask(
                (section === "索引"
                  ? meta?.indexes
                  : section === "外键"
                    ? meta?.references
                    : section === "检查约束"
                      ? meta?.checks
                      : meta?.options
                )?.join("\n") || "未查到可见定义",
              )
            }}</pre>
          </template>
        </template>
        <template v-else>
          <fieldset class="design-fields" :disabled="busy || !!plan">
            <template v-if="!name">
              <div class="line">
                <label v-if="!mysql"
                  >模式 <input v-model.trim="namespace" aria-label="模式"
                /></label>
                <label
                  >表名 <input v-model.trim="target" placeholder="表名"
                /></label>
                <span class="spacer"></span>
                <small>{{ items.length }} 个字段</small>
                <button
                  :disabled="items.length >= 128"
                  @click="items.push(newField())"
                >
                  ＋ 添加字段
                </button>
              </div>
              <div class="scroll">
                <table>
                  <thead>
                    <tr>
                      <th>字段名</th>
                      <th>类型</th>
                      <th>长度 / 精度</th>
                      <th>主键</th>
                      <th>自增</th>
                      <th>可空</th>
                      <th>默认值</th>
                      <th>注释</th>
                      <th>操作</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="(f, i) in items" :key="i">
                      <td>
                        <input
                          v-model.trim="f.name"
                          placeholder="字段名"
                          :aria-label="'字段名 ' + (i + 1)"
                        />
                      </td>
                      <td>
                        <select
                          v-model="f.type"
                          :aria-label="'类型 ' + (i + 1)"
                          @change="typeChanged(f)"
                        >
                          <option v-for="t in types" :key="t">{{ t }}</option>
                        </select>
                      </td>
                      <td>
                        <input
                          :aria-label="'长度 ' + (i + 1)"
                          type="number"
                          min="1"
                          v-if="['VARCHAR', 'DECIMAL'].includes(f.type)"
                          v-model.number="f.length"
                        />
                        <input
                          v-if="f.type === 'DECIMAL'"
                          type="number"
                          min="0"
                          :aria-label="'小数位 ' + (i + 1)"
                          v-model.number="f.scale"
                        />
                      </td>
                      <td>
                        <input
                          type="checkbox"
                          :aria-label="'主键 ' + (i + 1)"
                          v-model="f.primary"
                          @change="
                            f.primary
                              ? (f.nullable = false)
                              : (f.generated = false)
                          "
                        />
                      </td>
                      <td>
                        <input
                          type="checkbox"
                          :aria-label="'自增 ' + (i + 1)"
                          :disabled="!f.primary || !automatic(f)"
                          v-model="f.generated"
                          @change="
                            f.defaultMode = 'none';
                            f.defaultValue = '';
                          "
                        />
                      </td>
                      <td>
                        <input
                          type="checkbox"
                          :aria-label="'可空 ' + (i + 1)"
                          v-model="f.nullable"
                          :disabled="f.primary"
                        />
                      </td>
                      <td>
                        <select
                          :aria-label="'默认值类型 ' + (i + 1)"
                          :disabled="f.generated"
                          v-model="f.defaultMode"
                        >
                          <option value="none">无默认</option>
                          <option
                            v-if="!(mysql && f.type === 'TEXT')"
                            value="constant"
                          >
                            常量
                          </option>
                          <option
                            v-if="['DATETIME', 'TIMESTAMP'].includes(f.type)"
                            value="now"
                          >
                            当前时间
                          </option>
                        </select>
                        <input
                          v-if="f.defaultMode === 'constant'"
                          v-model="f.defaultValue"
                          :aria-label="'默认值 ' + (i + 1)"
                          placeholder="常量"
                        />
                      </td>
                      <td>
                        <input
                          v-model="f.comment"
                          :aria-label="'注释 ' + (i + 1)"
                          placeholder="可选"
                        />
                      </td>
                      <td>
                        <button
                          title="复制字段"
                          :disabled="items.length >= 128"
                          @click="
                            items.splice(i + 1, 0, {
                              ...f,
                              name: f.name + '_copy',
                              primary: false,
                              generated: false,
                            })
                          "
                        >
                          复制
                        </button>
                        <button
                          title="上移"
                          :disabled="!i"
                          @click="move(i, -1)"
                        >
                          ↑
                        </button>
                        <button
                          title="下移"
                          :disabled="i === items.length - 1"
                          @click="move(i, 1)"
                        >
                          ↓
                        </button>
                        <button
                          :disabled="items.length === 1"
                          @click="items.splice(i, 1)"
                        >
                          移除
                        </button>
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </template>
            <template v-else>
              <div class="line">
                <label
                  >类型
                  <select aria-label="结构类型" v-model="operation">
                    <option
                      v-for="v in [
                        '索引',
                        '主键',
                        '唯一约束',
                        '外键',
                        '检查约束',
                        '表注释',
                      ]"
                      :key="v"
                    >
                      {{ v }}
                    </option>
                  </select></label
                >
                <label v-if="operation === '表注释'"
                  >注释 <input placeholder="新表注释" v-model="tableNote"
                /></label>
                <label v-else-if="!(operation === '主键' && mysql)"
                  >名称
                  <input v-model.trim="indexName" placeholder="索引或约束名"
                /></label>
                <label v-if="operation === '外键'"
                  >引用表
                  <select v-model="reference" aria-label="引用表">
                    <option value="">请选择</option>
                    <option v-for="t in referencedTables" :key="t">
                      {{ t }}
                    </option>
                  </select></label
                >
              </div>
              <template v-if="operation !== '表注释'">
                <p class="failure" v-if="refError">{{ refError }}</p>
                <p>
                  按组成顺序选择字段<span v-if="operation === '外键'"
                    >，引用字段须完整匹配目标主键或唯一约束。删除和更新规则均为
                    RESTRICT。</span
                  >
                </p>
                <div class="columns">
                  <label v-for="f in meta?.fields" :key="f.name"
                    ><input
                      type="checkbox"
                      v-model="cols"
                      :value="f.name"
                      :disabled="
                        !cols.includes(f.name) &&
                        cols.length >= (operation === '检查约束' ? 1 : 16)
                      "
                    />
                    {{ f.name }} <small>{{ f.type }}</small></label
                  >
                </div>
                <table v-if="cols.length">
                  <thead>
                    <tr>
                      <th>顺序</th>
                      <th>字段</th>
                      <th>类型</th>
                      <th v-if="operation === '外键'">引用字段</th>
                      <th v-if="operation === '检查约束'">条件</th>
                      <th>调整顺序</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="(col, i) in cols" :key="col">
                      <td>{{ i + 1 }}</td>
                      <td>{{ col }}</td>
                      <td>{{ byName(col)?.type }}</td>
                      <td v-if="operation === '外键'">
                        <select
                          v-model="targets[i]"
                          :aria-label="'引用字段 ' + (i + 1)"
                          :disabled="!refFields.length"
                        >
                          <option
                            v-for="f in refFields"
                            :key="f.name"
                            :value="f.name"
                          >
                            {{ f.name }} · {{ f.type
                            }}{{ f.primary ? " · 主键" : "" }}
                          </option>
                        </select>
                      </td>
                      <td v-if="operation === '检查约束'">
                        <select v-model="comparison" aria-label="比较符">
                          <option
                            v-for="v in ['>=', '<=', '>', '<', '=']"
                            :key="v"
                          >
                            {{ v }}
                          </option>
                        </select>
                        <input
                          aria-label="比较值"
                          v-model.trim="bound"
                          inputmode="decimal"
                        />
                      </td>
                      <td>
                        <button
                          :disabled="!i"
                          @click="cols.splice(i - 1, 2, col, cols[i - 1])"
                        >
                          上移
                        </button>
                        <button
                          :disabled="i === cols.length - 1"
                          @click="cols.splice(i, 2, cols[i + 1], col)"
                        >
                          下移
                        </button>
                      </td>
                    </tr>
                  </tbody>
                </table>
              </template>
            </template>
            <div class="line">
              <strong>SQL 草稿</strong><span class="spacer"></span>
              <button :disabled="!ddl" @click="copyText(ddl)">复制 SQL</button>
              <button
                class="primary"
                v-if="mode"
                :disabled="!ddl || conflict"
                @click="review"
              >
                {{ busy ? "正在核对…" : "预览并保存" }}
              </button>
            </div>
            <p class="failure" v-if="conflict">
              此表还有未保存的字段修改，请先保存或撤销。
            </p>
            <p class="failure" v-if="problem">{{ problem }}</p>
            <pre>{{
              ddl ||
              (!name
                ? "请填写表名、字段和有效长度。新表需要主键，自增只支持首个整数主键。"
                : "请检查名称、字段顺序、已有约束和引用字段。")
            }}</pre>
            <small>{{
              mode
                ? "提交前将重新读取数据库定义。添加约束可能锁表并检查现有数据。"
                : "此操作只生成 SQL，请自行核对表定义。"
            }}</small>
          </fieldset>
        </template>
      </template>
    </div>
  </a-drawer>
  <a-modal
    :open="!!plan"
    :title="'确认' + (name ? '新增' + operation : '新建表')"
    :mask-closable="false"
    :closable="!busy"
    :keyboard="!busy"
    :confirm-loading="busy"
    :ok-button-props="{ disabled: !password.trim() || busy || conflict }"
    ok-text="验证密码并提交"
    cancel-text="返回修改"
    @cancel="!busy && discard()"
    @ok="apply"
  >
    <template v-if="plan && conn">
      <p>
        {{ conn.profile.name }} · {{ names[conn.profile.env] }} ·
        {{ mask(targetLabel(conn.profile)) }}
      </p>
      <strong>{{ conn.profile.database }} / {{ plan.table }}</strong>
      <pre class="verified">{{ mask(plan.sql) }}</pre>
      <p>
        变更前加密保存定义，保留 7 天。不会自动删除新增对象。{{
          mysql
            ? "MySQL 的结构变更会隐式提交。"
            : "PostgreSQL 在事务内核对结果。"
        }}
      </p>
      <a-input-password
        v-model:value="password"
        :disabled="busy"
        placeholder="当前连接密码"
        autocomplete="new-password"
      />
    </template>
  </a-modal>
</template>
<style scoped>
.object-panel {
  font-size: var(--font);
  color: var(--ink);
}
nav {
  display: flex;
  flex-wrap: wrap;
  gap: var(--gap);
  border-bottom: 1px solid var(--line);
  margin-bottom: var(--pad);
}
button,
label {
  padding: var(--gap);
  color: var(--secondary);
}
.on {
  border-bottom: 2px solid var(--brand);
  color: var(--accent);
}
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--wash);
  border-radius: var(--radius);
  padding: var(--pad);
  margin: var(--pad) 0;
  user-select: text;
}
table {
  width: 100%;
  border-collapse: collapse;
}
td,
th {
  text-align: left;
  padding: var(--sm);
  border-bottom: 1px solid var(--line);
}
input:not([type="checkbox"]),
select {
  max-width: calc(var(--lg) * 9);
  padding: var(--sm);
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: var(--sm);
  color: var(--text);
}
input[type="number"] {
  width: calc(var(--lg) * 4);
}
.design-fields {
  margin: 0;
  border: 0;
  min-width: 0;
  padding: 0;
}
.line,
.columns {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--gap);
  margin-block: var(--pad);
}
.line label {
  padding: 0;
}
.line label input,
.line label select {
  max-width: var(--title-compact);
}
.scroll {
  overflow: auto;
  max-height: 46vh;
}
.scroll table {
  white-space: nowrap;
}
.scroll thead {
  position: sticky;
  top: 0;
  background: var(--wash);
  z-index: 1;
}
.scroll input:not([type="checkbox"]) {
  width: calc(var(--lg) * 6);
}
.scroll input[type="number"] {
  width: calc(var(--lg) * 3.5);
}
.scroll td:last-child button {
  padding-inline: var(--sm);
}
.design-fields button:not(.primary) {
  color: var(--accent);
}
.design-fields button:disabled {
  color: var(--subtle);
  cursor: not-allowed;
}
.design-fields button.primary {
  color: var(--white);
  padding-inline: var(--pad);
}
.design-fields td button {
  display: inline-flex;
}
.design-fields td > :is(input, select) + input {
  margin-left: var(--sm);
}
.design-fields th {
  background: var(--wash);
  font-weight: 600;
  color: var(--secondary);
}
.design-fields td,
.design-fields th {
  padding-block: var(--gap);
}
.design-fields td:last-child {
  white-space: nowrap;
}
.design-fields td select[aria-label^="引用字段"] {
  max-width: var(--title-compact);
}
.design-fields button.primary:disabled {
  opacity: 0.5;
  color: var(--white);
}
.verified {
  max-height: 35vh;
  overflow: auto;
}
small {
  color: var(--secondary);
}
.columns {
  background: var(--wash);
  border-radius: var(--radius);
  max-height: 28vh;
  overflow: auto;
}
.columns label {
  cursor: pointer;
}
</style>
