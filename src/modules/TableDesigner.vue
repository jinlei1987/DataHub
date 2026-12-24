<script setup lang="ts">
import { shortcut } from "../api/client";
import { computed, ref, nextTick, watch } from "vue";
import { Modal, message } from "ant-design-vue";
import {
  ChevronDown,
  CircleAlert,
  KeyRound,
  Loader2,
  LockKeyhole,
  Plus,
  RefreshCw,
  Save,
  Search,
  Table2,
  Undo2,
} from "lucide-vue-next";
import { useWorkspace } from "../stores/workspace";
import { copyText } from "../api/clipboard";
import { defaultLabels, changed, type Definition } from "../api/schema";
import ContextMenu from "./ContextMenu.vue";
import SchemaReview from "./SchemaReview.vue";
const ws = useWorkspace();
const review = ref<InstanceType<typeof SchemaReview>>();
const menu = ref<InstanceType<typeof ContextMenu>>();
const grid = ref<HTMLElement>();
const original = computed(() => ws.tab?.result?.definitions ?? []);
const rows = computed(() => ws.tab?.schemaDraft ?? original.value);
const search = computed({
  get: () => ws.tab?.filter ?? "",
  set: (v: string) => {
    if (ws.tab) ws.tab.filter = v;
  },
});
const selected = computed({
  get: () => Number(ws.tab?.selectedField ?? 0),
  set: (v: number) => {
    if (ws.tab) ws.tab.selectedField = String(v);
  },
});
const visible = computed(() => {
  const term = search.value.trim().toLowerCase();
  return rows.value
    .map((field, i) => ({ field, i }))
    .filter(({ field, i }) => {
      const f = original.value[i];
      return (
        !term ||
        !f ||
        [f.name, f.type, f.comment].some((x) => x.toLowerCase().includes(term))
      );
    });
});
const current = computed(
  () => visible.value.find((v) => v.i === selected.value) ?? visible.value[0],
);
const dirty = computed(
  () => rows.value.filter((f, i) => changed(original.value[i], f)).length,
);
const mysql = computed(() => ws.current.profile.kind === "mysql");
const allowed = computed(() => ws.canDesign && !!ws.tab?.result?.schemaVersion);
const types = computed(() => ws.tab?.result?.types ?? []);
const temporal = (type: string) => ["TIMESTAMP", "DATETIME"].includes(type);
const integers = [
  "TINYINT",
  "SMALLINT",
  "MEDIUMINT",
  "INT",
  "INTEGER",
  "BIGINT",
];
function options(i: number) {
  const f = original.value[i];
  if (!f) return types.value;
  if (f.primary) return [f.type];
  const group = integers.includes(f.type)
    ? integers
    : ["VARCHAR", "TEXT"].includes(f.type)
      ? ["VARCHAR", "TEXT"]
      : [f.type];
  return types.value.filter((t) => group.includes(t));
}
function replace(i: number, patch: Partial<Definition>) {
  const tab = ws.tab;
  if (!tab || !allowed.value || rows.value[i]?.locked) return;
  const draft = tab.schemaDraft ?? [...original.value];
  draft[i] = { ...draft[i], ...patch };
  tab.schemaDraft = draft;
}
function text(event: Event) {
  return (event.target as HTMLInputElement).value;
}
function number(event: Event) {
  const value = (event.target as HTMLInputElement).valueAsNumber;
  return Number.isFinite(value) ? value : null;
}
function setType(i: number, type: string) {
  const f = rows.value[i],
    old = original.value[i];
  const same = old?.type === type;
  const sized = type === "VARCHAR" || type === "DECIMAL";
  const patch: Partial<Definition> = {
    type,
    length: sized ? (same ? old.length : type === "VARCHAR" ? 255 : 10) : null,
    scale: type === "DECIMAL" ? (same ? old.scale : 2) : null,
    suffix: same
      ? old.suffix
      : integers.includes(type) && old?.suffix.includes("UNSIGNED")
        ? " UNSIGNED"
        : "",
  };
  if (
    (f.defaultMode === "now" && !temporal(type)) ||
    (mysql.value && type === "TEXT" && f.defaultMode === "constant")
  ) {
    patch.defaultMode = "none";
    patch.defaultValue = "";
  }
  replace(i, patch);
}
function setMode(i: number, e: Event) {
  const mode = text(e) as Definition["defaultMode"];
  replace(i, {
    defaultMode: mode,
    defaultValue: mode === "now" ? "CURRENT_TIMESTAMP" : "",
  });
}
function focus(i: number) {
  selected.value = i;
  nextTick(() => {
    const input = grid.value?.querySelector<HTMLInputElement>(
      '[data-row="' + i + '"] input',
    );
    input?.focus();
    input?.select();
  });
}
function add() {
  if (!allowed.value || !ws.tab) return;
  if (rows.value.length >= 128) {
    message.warning("单表编辑最多支持 128 个字段");
    return;
  }
  search.value = "";
  const i = rows.value.length;
  replace(i, {
    name: "",
    type: "VARCHAR",
    length: 255,
    scale: null,
    nullable: true,
    defaultMode: "none",
    defaultValue: "",
    comment: "",
    primary: false,
    suffix: "",
    locked: "",
  });
  focus(i);
}
function revert(i: number) {
  const draft = ws.tab?.schemaDraft;
  if (!draft) return;
  if (original.value[i]) draft[i] = original.value[i];
  else draft.splice(i, 1);
  selected.value = Math.max(0, Math.min(i, draft.length - 1));
}
function reset(refresh = false) {
  const tab = ws.tab;
  if (!tab) return;
  const apply = () => {
    if (ws.tab !== tab) return;
    tab.schemaDraft = undefined;
    selected.value = 0;
    if (refresh) void ws.refresh();
  };
  if (!dirty.value) return apply();
  Modal.confirm({
    title: refresh ? "放弃未保存的修改并刷新？" : "撤销本次表设计修改？",
    content: "将丢弃 " + dirty.value + " 个字段的草稿，数据库保持不变。",
    okText: refresh ? "放弃并刷新" : "撤销修改",
    cancelText: "取消",
    onOk: apply,
  });
}
import ObjectDetails from "./ObjectDetails.vue";
const info = ref<InstanceType<typeof ObjectDetails>>();
function actions(event: MouseEvent, field: Definition, i: number) {
  selected.value = i;
  menu.value?.show(event, [
    { label: "复制字段名", run: () => copyText(field.name) },
    {
      label: "复制为新字段",
      disabled: !!field.locked || !allowed.value || rows.value.length >= 128,
      run: () => {
        const idx = rows.value.length;
        search.value = "";
        replace(idx, {
          ...field,
          name: field.name + "_copy",
          primary: false,
          nullable: true,
          suffix: "",
        });
        focus(idx);
      },
    },
    {
      label: "重命名",
      disabled: !allowed.value || !!field.locked,
      run: () => focus(i),
    },
    {
      label: original.value[i] ? "撤销此字段修改" : "移除未保存的字段",
      disabled: !changed(original.value[i], field),
      run: () => revert(i),
    },
  ]);
}
function save() {
  if (dirty.value && allowed.value) void review.value?.save();
}
defineExpose({ save });
watch(original, () => menu.value?.close());
</script>
<template>
  <section v-if="ws.tab" class="designer" aria-label="表结构设计">
    <div class="design-tools">
      <button
        class="save"
        :disabled="!allowed || !dirty"
        :title="shortcut('预览并保存 ⌘ S')"
        @click="save"
      >
        <Save />保存<span v-if="dirty">{{ dirty }}</span>
      </button>
      <button :disabled="!allowed" @click="add"><Plus />新增字段</button>
      <button :disabled="!dirty" @click="reset()"><Undo2 />撤销</button>
      <span class="rule" />
      <button
        title="刷新表结构"
        aria-label="刷新表结构"
        :disabled="!!ws.tab.running"
        @click="reset(true)"
      >
        <RefreshCw />
      </button>
      <button
        v-if="ws.catalogs[ws.tab.id]?.paging"
        @click="info?.show(ws.current, ws.tab!.object!, '索引')"
      >
        索引与约束</button
      ><button
        v-if="ws.catalogs[ws.tab.id]?.paging"
        :disabled="!!dirty || !!ws.tab.running"
        :title="dirty ? '请先保存或撤销字段修改' : '新增索引或约束'"
        @click="info?.show(ws.current, ws.tab!.object!, '新增结构')"
      >
        新增结构
      </button>
      <span class="spacer" />
      <div class="search">
        <Search /><input
          type="search"
          placeholder="搜索字段、类型或注释"
          aria-label="搜索字段"
          v-model="search"
        />
      </div>
      <span class="rule" />
      <button @click="ws.preview(ws.current, ws.tab.object!)">
        <Table2 />打开数据
      </button>
    </div>
    <div v-if="ws.tab.running" class="empty">
      <Loader2 class="spin" />正在读取表结构…<button @click="ws.cancel()">
        取消
      </button>
    </div>
    <div v-else-if="!original.length" class="empty">
      <template v-if="ws.tab.error"><CircleAlert />{{ ws.tab.error }}</template
      ><button @click="ws.refresh()">
        <RefreshCw />{{ ws.tab.error ? "重试" : "加载表结构" }}
      </button>
    </div>
    <template v-else>
      <div class="structure" ref="grid">
        <table aria-label="字段列表">
          <colgroup>
            <col class="ordinal" />
            <col class="name" />
            <col class="type" />
            <col class="size" />
            <col class="scale" />
            <col class="flag" />
            <col class="key" />
            <col class="default" />
            <col />
          </colgroup>
          <thead>
            <tr>
              <th>#</th>
              <th>字段名</th>
              <th>数据类型</th>
              <th>长度 / 精度</th>
              <th>小数位</th>
              <th>允许空</th>
              <th>主键</th>
              <th>默认值</th>
              <th>注释</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="{ field: f, i } in visible"
              :key="i"
              :data-row="i"
              :aria-selected="current?.i === i"
              :class="{ changed: changed(original[i], f) }"
              @focusin="selected = i"
              @click="selected = i"
              @contextmenu.prevent="actions($event, f, i)"
              :title="f.locked || undefined"
            >
              <td>
                <LockKeyhole v-if="f.locked" /><template v-else>{{
                  i + 1
                }}</template>
              </td>
              <td>
                <input
                  :aria-label="'字段名 ' + (i + 1)"
                  :value="f.name"
                  :title="f.name"
                  placeholder="新字段名"
                  :disabled="!allowed || !!f.locked"
                  @input="replace(i, { name: text($event) })"
                  @dblclick="focus(i)"
                />
              </td>
              <td>
                <div class="pick">
                  <select
                    :aria-label="'类型 ' + (i + 1)"
                    :value="f.type"
                    :disabled="!allowed || !!f.locked || options(i).length < 2"
                    @change="setType(i, text($event))"
                  >
                    <option
                      v-for="type in f.locked ? [f.type] : options(i)"
                      :key="type"
                      :value="type"
                    >
                      {{ type }}{{ type === f.type ? f.suffix : "" }}
                    </option></select
                  ><ChevronDown />
                </div>
              </td>
              <td>
                <input
                  v-if="['VARCHAR', 'DECIMAL'].includes(f.type)"
                  :aria-label="'长度或精度 ' + (i + 1)"
                  type="number"
                  min="1"
                  :value="f.length"
                  :disabled="!allowed || !!f.locked || f.primary"
                  @input="replace(i, { length: number($event) })"
                />
              </td>
              <td>
                <input
                  v-if="f.type === 'DECIMAL'"
                  type="number"
                  min="0"
                  :max="f.length ?? undefined"
                  :aria-label="'小数位 ' + (i + 1)"
                  :value="f.scale"
                  :disabled="!allowed || !!f.locked || f.primary"
                  @input="replace(i, { scale: number($event) })"
                />
              </td>
              <td>
                <input
                  type="checkbox"
                  :aria-label="'允许空 ' + (i + 1)"
                  :checked="f.nullable"
                  :disabled="
                    !allowed || !!f.locked || f.primary || !original[i]
                  "
                  @change="replace(i, { nullable: !f.nullable })"
                />
              </td>
              <td><KeyRound v-if="f.primary" aria-label="主键" /></td>
              <td>
                <div class="default-cell">
                  <div class="pick">
                    <select
                      :aria-label="'默认值类型 ' + (i + 1)"
                      :value="f.defaultMode"
                      :disabled="!allowed || !!f.locked"
                      @change="setMode(i, $event)"
                    >
                      <option value="none">{{ defaultLabels.none }}</option>
                      <option value="null" :disabled="!f.nullable">NULL</option>
                      <option
                        value="constant"
                        :disabled="mysql && f.type === 'TEXT'"
                      >
                        常量
                      </option>
                      <option v-if="temporal(f.type)" value="now">
                        CURRENT_TIMESTAMP
                      </option>
                      <option
                        v-if="f.defaultMode === 'special'"
                        value="special"
                      >
                        特殊表达式
                      </option></select
                    ><ChevronDown />
                  </div>
                  <input
                    v-if="f.defaultMode === 'constant'"
                    :aria-label="'默认值 ' + (i + 1)"
                    :value="f.defaultValue"
                    :disabled="!allowed || !!f.locked"
                    :title="f.defaultValue"
                    :placeholder="
                      ['VARCHAR', 'TEXT'].includes(f.type)
                        ? '空字符串'
                        : '输入值'
                    "
                    @input="replace(i, { defaultValue: text($event) })"
                  />
                </div>
              </td>
              <td>
                <input
                  :aria-label="'注释 ' + (i + 1)"
                  :value="f.comment"
                  :title="f.comment"
                  :disabled="!allowed || !!f.locked"
                  @input="replace(i, { comment: text($event) })"
                />
              </td>
            </tr>
          </tbody>
        </table>
        <div class="empty" v-if="!visible.length">
          未找到匹配的字段<button @click="search = ''">清空搜索</button>
        </div>
      </div>
      <footer class="pages">
        <strong>{{ ws.tab.object }}</strong><span class="rule" /><span
          >{{ rows.length }} 个字段</span
        >
        <span v-if="dirty" class="pending">{{ dirty }} 个字段未保存</span>
        <span class="spacer" />
        <span v-if="!allowed">当前结构只读</span>
        <span v-else-if="current?.field.locked">{{
          current.field.locked
        }}</span>
        <span v-else-if="current?.field.primary">主键的类型和可空性受保护</span>
        <span v-else-if="current?.field.defaultMode === 'null'"
          >数据库可能将 NULL 归为无默认值</span
        >
        <span v-else-if="current && !original[current.i]"
          >新增列允许 NULL，恢复时保留新增列</span
        >
        <span v-else>{{ shortcut("直接编辑单元格，按 ⌘ S 预览并保存") }}</span>
      </footer>
    </template>
    <ObjectDetails ref="info" /><ContextMenu ref="menu" /><SchemaReview
      ref="review"
    />
  </section>
</template>
<style scoped>
.designer {
  display: flex;
  flex: 1;
  min-height: 0;
  min-width: 0;
  flex-direction: column;
}
.design-tools {
  display: flex;
  align-items: center;
  gap: var(--sm);
  padding: 0 var(--pad);
  height: var(--tool);
  flex: none;
  border-bottom: 1px solid var(--line);
}
.design-tools button {
  font-size: var(--font);
}
.design-tools .save:not(:disabled) {
  background: var(--brand);
  color: var(--white);
}
.save span {
  font-size: var(--small);
  font-weight: 600;
}
.design-tools .search {
  width: calc(var(--lg) * 12);
  min-width: 0;
}
.structure {
  overflow: auto;
  flex: 1;
  min-height: 0;
  user-select: text;
}
table {
  width: 100%;
  min-width: calc(var(--lg) * 61);
  table-layout: fixed;
  border-spacing: 0;
  text-align: left;
}
.ordinal,
.key {
  width: var(--tool);
}
.name {
  width: 18%;
}
.type {
  width: 15%;
}
.size {
  width: calc(var(--lg) * 5.5);
}
.scale,
.flag {
  width: calc(var(--lg) * 4);
}
.default {
  width: 18%;
}
th,
td {
  height: calc(var(--row) + var(--sm));
  padding: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  border-bottom: 1px solid var(--grid);
  border-right: 1px solid var(--grid);
}
th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--wash);
  font-weight: 600;
  font-size: var(--small);
  color: var(--text);
  border-bottom-color: var(--line);
  padding-inline: var(--gap);
}
:is(td, th):is(
  :first-child,
  :nth-child(4),
  :nth-child(5),
  :nth-child(6),
  :nth-child(7)
) {
  text-align: center;
}
td:first-child {
  color: var(--secondary);
  font-size: var(--small);
}
td svg {
  vertical-align: middle;
  color: var(--secondary);
  width: var(--font);
  height: var(--font);
}
td:nth-child(7) svg {
  color: var(--amber);
  width: var(--lg);
  height: var(--lg);
}
td input:not([type="checkbox"]),
td select {
  display: block;
  min-width: 0;
  width: 100%;
  height: 100%;
  padding-inline: var(--gap);
  font: inherit;
  border: 0;
  background: transparent;
  border-radius: 0;
  outline: none;
  color: inherit;
  text-overflow: ellipsis;
  appearance: none;
}
td input[type="checkbox"] {
  accent-color: var(--brand);
  cursor: pointer;
  vertical-align: middle;
}
td input[type="number"] {
  text-align: center;
  appearance: textfield;
}
td input::-webkit-inner-spin-button {
  appearance: none;
}
td:nth-child(2),
td:nth-child(3) {
  font-family: var(--mono);
}
td select {
  cursor: pointer;
  padding-right: var(--xl);
}
td select option {
  background: var(--bg);
  color: var(--ink);
}
td :disabled {
  cursor: default;
  opacity: 1;
  -webkit-text-fill-color: currentColor;
}
td select:disabled + svg {
  display: none;
}
td:nth-child(8) select {
  color: var(--secondary);
  font-size: var(--small);
}
.pick {
  position: relative;
  min-width: 0;
  height: 100%;
  flex: 1;
}
.pick svg {
  position: absolute;
  right: var(--sm);
  top: 50%;
  transform: translateY(-50%);
  pointer-events: none;
}
.default-cell {
  display: flex;
  height: 100%;
  align-items: center;
}
.default-cell:has(input) .pick {
  flex: 0 0 calc(var(--lg) * 4);
  border-right: 1px solid var(--grid);
}
tbody tr:hover {
  background: var(--hover);
}
tbody tr[aria-selected="true"] {
  background: var(--tint);
}
tbody tr[aria-selected="true"] td:first-child {
  box-shadow: inset var(--sm) 0 var(--accent);
  color: var(--accent);
}
tbody tr.changed td:first-child {
  box-shadow: inset var(--sm) 0 var(--amber);
  color: var(--amber);
  font-weight: 600;
}
td:focus-within {
  background: var(--bg);
  box-shadow: inset 0 0 0 1px var(--accent);
}
.pages strong {
  color: var(--ink);
  max-width: 30%;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pending {
  color: var(--amber);
}
.pages {
  overflow: hidden;
  white-space: nowrap;
}
</style>
