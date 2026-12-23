<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  CircleAlert,
  KeyRound,
  Loader2,
  MessageSquareText,
  PencilLine,
  Plus,
  RefreshCw,
  Search,
  Table2,
} from "lucide-vue-next";
import type { Field } from "../api/client";
import { copyText } from "../api/clipboard";
import { useWorkspace } from "../stores/workspace";
import ContextMenu from "./ContextMenu.vue";
import TableEditor from "./TableEditor.vue";

const ws = useWorkspace();
const editor = ref<InstanceType<typeof TableEditor>>();
const menu = ref<InstanceType<typeof ContextMenu>>();
const fields = computed(() => ws.tab?.result?.fields);
const search = computed({
  get: () => ws.tab?.filter ?? "",
  set: (value: string) => {
    if (ws.tab?.view === "design") ws.tab.filter = value;
  },
});
const selected = computed({
  get: () => ws.tab?.selectedField ?? "",
  set: (value: string) => {
    if (ws.tab?.view === "design") ws.tab.selectedField = value;
  },
});
const postgres = computed(() => ws.current.profile.kind === "postgres");
const visible = computed(() => {
  const needle = search.value.trim().toLowerCase();
  return (fields.value ?? [])
    .map((field, index) => ({ field, index }))
    .filter(
      ({ field }) =>
        !needle ||
        [field.name, field.type, field.comment].some((v) =>
          v?.toLowerCase().includes(needle),
        ),
    );
});
const current = computed(
  () =>
    visible.value.find(({ field }) => field.name === selected.value)?.field ??
    visible.value[0]?.field,
);
const primary = computed(() => fields.value?.filter((f) => f.primary).length);
function commentEnabled(field?: Field) {
  return (
    !!field &&
    postgres.value &&
    ws.canDesign &&
    !field.comment?.includes("****")
  );
}
function rename(field?: Field) {
  if (field && ws.canDesign) editor.value?.design("rename", field);
}
function comment(field?: Field) {
  if (commentEnabled(field)) editor.value?.design("comment", field);
}
function actions(e: MouseEvent, field: Field) {
  selected.value = field.name;
  menu.value?.show(e, [
    { label: "复制字段名", run: () => copyText(field.name) },
    { label: "重命名", disabled: !ws.canDesign, run: () => rename(field) },
    ...(postgres.value
      ? [
          {
            label: "编辑注释",
            disabled: !commentEnabled(field),
            run: () => comment(field),
          },
        ]
      : []),
  ]);
}
function move(event: KeyboardEvent, step: number) {
  const row = event.currentTarget as HTMLTableRowElement;
  const next = step > 0 ? row.nextElementSibling : row.previousElementSibling;
  const item = visible.value[row.sectionRowIndex + step];
  if (item && next instanceof HTMLTableRowElement) {
    selected.value = item.field.name;
    next.focus();
  }
}
watch(fields, () => menu.value?.close());
</script>

<template>
  <section v-if="ws.tab" class="designer" aria-label="表结构设计">
    <div class="design-tools">
      <button
        class="add-field"
        :disabled="!ws.canDesign"
        @click="editor?.design('add')"
      >
        <Plus />新增字段
      </button>
      <button :disabled="!current || !ws.canDesign" @click="rename(current)">
        <PencilLine />重命名
      </button>
      <button
        v-if="postgres"
        :disabled="!commentEnabled(current)"
        @click="comment(current)"
      >
        <MessageSquareText />编辑注释
      </button>
      <span class="rule" />
      <button
        title="刷新表结构"
        aria-label="刷新表结构"
        :disabled="!!ws.tab.running"
        @click="ws.refresh()"
      >
        <RefreshCw />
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
    <div v-else-if="!fields" class="empty">
      <template v-if="ws.tab.error"><CircleAlert />{{ ws.tab.error }}</template>
      <button @click="ws.refresh()">
        <RefreshCw />{{ ws.tab.error ? "重试" : "加载表结构" }}
      </button>
    </div>
    <template v-else>
      <div class="structure">
        <table aria-label="字段列表">
          <colgroup>
            <col class="ordinal" />
            <col class="name" />
            <col class="type" />
            <col class="flag" />
            <col class="flag" />
            <col />
          </colgroup>
          <thead>
            <tr>
              <th>#</th>
              <th>字段名</th>
              <th>数据类型</th>
              <th>主键</th>
              <th>可空</th>
              <th>注释</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="{ field, index } in visible"
              :key="field.name"
              :aria-selected="current === field"
              :tabindex="current === field ? 0 : -1"
              @click="selected = field.name"
              @contextmenu.prevent="actions($event, field)"
              @keydown.enter.prevent="rename(field)"
              @keydown.down.prevent="move($event, 1)"
              @keydown.up.prevent="move($event, -1)"
            >
              <td>{{ index + 1 }}</td>
              <td :title="field.name" @dblclick="rename(field)">
                {{ field.name }}
              </td>
              <td :title="field.type">{{ field.type }}</td>
              <td><KeyRound v-if="field.primary" aria-label="主键" /></td>
              <td>{{ field.nullable ? "是" : "否" }}</td>
              <td
                :title="field.comment || undefined"
                @dblclick="comment(field)"
              >
                {{ field.comment }}
              </td>
            </tr>
          </tbody>
        </table>
        <div class="empty" v-if="!visible.length">
          未找到匹配的字段<button @click="search = ''">清空搜索</button>
        </div>
      </div>
      <footer class="pages">
        <strong :title="ws.tab.object">{{ ws.tab.object }}</strong>
        <span class="rule" /><span
          >{{ search ? visible.length + " / " : ""
          }}{{ fields.length }} 个字段</span
        >
        <span>{{ primary ? primary + " 个主键字段" : "无主键" }}</span>
        <span class="spacer" />
        <span v-if="!ws.canDesign">当前结构只读</span>
        <span v-else-if="current?.generated">所选字段由数据库自动生成</span>
        <span v-else>双击字段名可重命名</span>
      </footer>
    </template>
    <ContextMenu ref="menu" />
    <TableEditor ref="editor" />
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
.design-tools .add-field {
  color: var(--accent);
  font-weight: 500;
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
  min-width: calc(var(--lg) * 38);
  table-layout: fixed;
  border-spacing: 0;
  text-align: left;
}
.ordinal {
  width: var(--head);
}
.name {
  width: 26%;
}
.type {
  width: 21%;
}
.flag {
  width: calc(var(--lg) * 4);
}
th,
td {
  height: calc(var(--row) + var(--sm));
  padding: 0 var(--pad);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  border-bottom: 1px solid var(--grid);
  border-right: 1px solid var(--grid);
}
th {
  position: sticky;
  top: 0;
  background: var(--wash);
  font-weight: 600;
  font-size: var(--small);
  color: var(--text);
  border-bottom-color: var(--line);
}
:is(td, th):is(:first-child, :nth-child(4), :nth-child(5)) {
  text-align: center;
}
td:first-child {
  color: var(--secondary);
  font-size: var(--small);
}
td:nth-child(2),
td:nth-child(3) {
  font-family: var(--mono);
}
td:nth-child(3),
td:last-child {
  color: var(--text);
}
td svg {
  vertical-align: middle;
  color: var(--amber);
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
tbody tr:focus-visible {
  outline: 1px solid var(--accent);
  outline-offset: -1px;
}
.pages strong {
  color: var(--ink);
  max-width: 35%;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
