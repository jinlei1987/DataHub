<script setup lang="ts">
import { shortcut } from "../api/client";
import { computed, ref, watch } from "vue";
import { Modal as AModal } from "ant-design-vue";
import {
  Trash2,
  Table2,
  Columns3,
  MessageSquareText,
  Terminal,
  Search,
  RefreshCw,
  Download,
  Copy,
  ChevronLeft,
  ChevronRight,
  Loader2,
  CircleAlert,
} from "lucide-vue-next";
import { OBJECT_TYPES } from "./object-types";
import { useWorkspace } from "../stores/workspace";
import ContextMenu from "./ContextMenu.vue";
import MongoOptions from "./MongoOptions.vue";
import JsonTree from "../components/JsonTree.vue";
import { mask } from "../api/privacy";
const json = ref<unknown>(),
  tree = ref(false),
  mongo = computed(() => ws.current.profile.kind === "mongo");
import RedisValue from "./RedisValue.vue";
const redisValue = ref<InstanceType<typeof RedisValue>>();
import BatchEditor from "./BatchEditor.vue";
const batch = ref<InstanceType<typeof BatchEditor>>();
import TableEditor from "./TableEditor.vue";
import { useGrid } from "./use-grid";
import { resultCell } from "../api/sql";
import { copyText } from "../api/clipboard";
const ws = useWorkspace(),
  result = computed(() => ws.tab?.result),
  tablePage = computed(() => ws.tab?.view === "data"),
  object = computed(() => ws.tab?.object ?? result.value?.object);
const dataKind = computed(() =>
  ws.objectKind(ws.current.id, object.value || ""),
);
const editor = ref<InstanceType<typeof TableEditor>>(),
  menu = ref<InstanceType<typeof ContextMenu>>();
const {
  locate,
  visible,
  layout,
  save,
  setColumn,
  columns,
  numeric,
  remote,
  page,
  pageSize,
  offset,
  sorts,
  indices,
  current,
  total,
  pages,
  data,
  search,
  jump,
  resize,
  sort,
  condition,
  conditions,
  any,
  filters,
  addRule,
  apply,
  picked,
  begin,
  extend,
  entire,
  rectangle,
  stats,
  selection,
  download,
  exporting,
  exported,
  cancelExport,
  clear,
} = useGrid();
const inspector = ref(""),
  inspectTitle = ref(""),
  showDetail = ref(false);
function inspect(title: string, value: string | null) {
  json.value = undefined;
  tree.value = false;
  inspectTitle.value = title;
  inspector.value = value ?? "NULL";
  try {
    if (value && /^[{[]/.test(value))
      inspector.value = JSON.stringify(
        (json.value = JSON.parse(value)),
        null,
        2,
      );
  } catch {}
  showDetail.value = true;
}
const aliases: Record<string, string> = {
  order_no: "订单编号",
  customer: "客户名称",
  region: "地区",
  amount: "金额 (¥)",
  status: "状态",
  ordered_at: "下单时间",
};
function comment(col: string, j: number) {
  return ws.tab?.id === "demo" ? aliases[col] : result.value?.comments?.[j];
}
const commentsOn = computed(() => layout.value.comments ?? ws.showComments);
const twoLines = computed(
  () => commentsOn.value && columns.value.some(comment),
);
function toggle() {
  if (!tablePage.value) ws.toggleComments();
  else {
    layout.value.comments = !commentsOn.value;
    save();
  }
}
watch([() => ws.active, result], () => {
  menu.value?.close();
  showDetail.value = false;
  condition.value = false;
});
function resizeColumn({
  column,
  resizeWidth,
}: {
  column: { field: string };
  resizeWidth: number;
}) {
  if (column.field?.startsWith("c") && resizeWidth) {
    layout.value.widths[Number(column.field.slice(1))] = resizeWidth;
    save();
  }
}
function keyboard(e: KeyboardEvent) {
  const r = rectangle.value;
  if (!r) return;
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "c") {
    e.preventDefault();
    selection("plain");
  }
  if (e.key === "Escape") {
    if (ws.tab) ws.tab.selection = undefined;
    clear();
  }
  if (e.key === "F2" || e.key === "Enter") {
    e.preventDefault();
    if (e.key === "F2" && tablePage.value && ws.canDesign)
      batch.value?.show("edit", current.value[r.top], r.cols[0]);
    else editor.value?.editCell(current.value[r.top], r.cols[0]);
  }
  if (e.key === "Tab") {
    e.preventDefault();
    const i =
      r.top * visible.value.length +
      visible.value.indexOf(r.cols[0]) +
      (e.shiftKey ? -1 : 1);
    if (i >= 0 && i < current.value.length * visible.value.length)
      entire(
        Math.floor(i / visible.value.length),
        visible.value[i % visible.value.length],
      );
  }
}
function exportMenu(e: MouseEvent) {
  if (!tablePage.value && !rectangle.value && !ws.tab?.cursor)
    return download("loaded");
  menu.value?.show(e, [
    {
      label: "当前页 · " + current.value.length + " 行",
      run: () => download("page"),
    },
    {
      label: "选中区域",
      disabled: !rectangle.value,
      run: () => download("selection"),
    },
    ...(ws.tab?.cursor
      ? [{ label: "完整查询结果 · 分批导出", run: () => download("cursor") }]
      : []),
    {
      disabled: mongo.value,
      label: remote.value
        ? "全部匹配 · 分批导出"
        : "已加载筛选结果 · " + indices.value.length + " 行",
      run: () => download("all"),
    },
  ]);
}
function headerMenu(e: MouseEvent, j: number) {
  const col = columns.value[j];
  menu.value?.show(e, [
    { label: "复制字段名", run: () => copyText(col) },
    { label: commentsOn.value ? "隐藏注释" : "显示注释", run: toggle },
    { label: "选中整列", run: () => entire(undefined, j) },
    {
      label: layout.value.fixed.includes(j) ? "取消冻结" : "冻结此列",
      run: () => setColumn(j, "pin"),
    },
    {
      label: "隐藏此列",
      disabled: visible.value.length === 1,
      run: () => setColumn(j, "hide"),
    },
    { label: "适应内容宽度", run: () => setColumn(j, "fit") },
    { label: "向左移动", run: () => setColumn(j, "left") },
    { label: "向右移动", run: () => setColumn(j, "right") },
    { label: "恢复默认布局", run: () => setColumn(j, "reset") },
    {
      label: "字段详情",
      run: () =>
        inspect(
          col,
          [
            result.value?.originals?.[j],
            result.value?.fields?.[j]?.type ?? result.value?.columnTypes?.[j],
            comment(col, j),
            result.value?.fields?.[j]?.nullable === false ? "不允许 NULL" : "",
          ]
            .filter(Boolean)
            .join("\n"),
        ),
    },
  ]);
}
const selectedRows = computed(() =>
  rectangle.value
    ? current.value.slice(rectangle.value.top, rectangle.value.bottom + 1)
    : [],
);
function rowAction(mode: "copy" | "deleteRows") {
  const ids = selectedRows.value;
  if (ids.length) batch.value?.show(mode, ids[0], undefined, ids);
}
function cellMenu(e: MouseEvent, i: number, j: number) {
  const r = result.value;
  if (!r) return;
  const row = r.rows[i],
    enabled = editor.value?.canEdit(i, j),
    index = current.value.indexOf(i);
  if (!picked(index, j)) entire(index, j);
  menu.value?.show(e, [
    { label: "复制值", run: () => copyText(resultCell(row[j])) },
    {
      label: "复制行",
      run: () =>
        copyText(visible.value.map((k) => resultCell(row[k])).join("\t")),
    },
    {
      label: "编辑",
      disabled: !enabled,
      run: () => editor.value?.editCell(i, j),
    },
    {
      label: "设为 NULL",
      disabled: !enabled || !r.fields?.[j]?.nullable || row[j] === null,
      run: () => editor.value?.editCell(i, j, true),
    },
    ...(tablePage.value
      ? [
          {
            label: "批量编辑本页",
            disabled: !enabled,
            run: () => batch.value?.show("edit", i, j),
          },
          {
            label: "复制为新记录",
            disabled:
              !ws.canDesign || !r.versions || dataKind.value !== "table",
            run: () => rowAction("copy"),
          },
          {
            label: "删除选中记录",
            disabled:
              !ws.canDesign || !r.versions || dataKind.value !== "table",
            run: () => rowAction("deleteRows"),
          },
        ]
      : []),
    { label: "查看完整内容", run: () => inspect(columns.value[j], row[j]) },
    { label: "选中整行", run: () => entire(index) },
    { label: "复制选区（含表头）", run: () => selection("headers") },
    { label: "复制为 JSON", run: () => selection("json") },
    {
      label: "复制为 INSERT",
      disabled: !tablePage.value,
      run: () => selection("sql"),
    },
    ...(remote.value && !mongo.value
      ? [
          {
            label: "按此值筛选",
            run: () =>
              filters(
                columns.value[j],
                row[j] === null ? "null" : "=",
                row[j] ?? "",
              ),
          },
          { label: "筛选空值", run: () => filters(columns.value[j], "null") },
          {
            label: "排除此值",
            run: () =>
              filters(
                columns.value[j],
                row[j] === null ? "notnull" : "<>",
                row[j] ?? "",
              ),
          },
        ]
      : []),
  ]);
}
function copy() {
  if (!result.value) return;
  const ids = visible.value;
  return copyText(
    [
      ids.map((i) => columns.value[i]),
      ...indices.value.map((i) => ids.map((j) => result.value!.rows[i][j])),
    ]
      .map((r) => r.map((v) => resultCell(v)).join("\t"))
      .join("\n"),
  );
}
</script>
<template>
  <section v-if="ws.tab" class="results">
    <div class="resultbar">
      <select
        v-if="ws.tab.group"
        aria-label="脚本结果"
        :value="ws.tab.groupIndex"
        @change="
          ws.pickGroup(Number(($event.target as HTMLSelectElement).value))
        "
      >
        <option v-for="(r, i) in ws.tab.group" :key="i" :value="i">
          结果 {{ i + 1 }} · {{ r.rows.length }} 行
        </option>
      </select>
      <template v-if="tablePage">
        <strong class="data-title" :data-object-kind="dataKind"
          ><component :is="OBJECT_TYPES[dataKind].icon" />{{
            OBJECT_TYPES[dataKind].title
          }}</strong
        >
        <span class="rule" />
        <button
          v-if="dataKind === 'table'"
          @click="ws.preview(ws.current, ws.tab.object!, true)"
        >
          <Columns3 />设计表
        </button>
        <button v-if="ws.canDesign && result?.versions" @click="batch?.show()">
          批量编辑</button
        ><button
          v-if="ws.canDesign && result?.versions"
          @click="batch?.show('new')"
        >
          新增
        </button>
        <button
          v-if="ws.canDesign && result?.versions && dataKind === 'table'"
          @click="batch?.importFile()"
        >
          导入
        </button>
        <button
          v-if="ws.canDesign && result?.versions && dataKind === 'table'"
          class="remove-rows"
          :disabled="!selectedRows.length"
          @click="rowAction('deleteRows')"
        >
          <Trash2 />删除{{
            selectedRows.length ? " " + selectedRows.length + " 行" : ""
          }}
        </button>
        <span
          class="muted"
          v-if="result"
          :title="
            !result?.versions
              ? '视图、无主键、非原始表或元数据受限'
              : '主键、生成列及脱敏字段受保护'
          "
          >{{
            ws.canDesign &&
            result.versions &&
            result.fields?.some((f) => f.editable)
              ? "可编辑"
              : "只读"
          }}</span
        >
      </template>
      <template v-else>
        <button
          :class="{ selected: ws.pane === 'result' }"
          @click="ws.pane = 'result'"
        >
          <Table2 />结果集<span v-if="result"
            >{{ result.rows.length }}{{ result.more ? "+" : "" }}</span
          >
        </button>
        <button
          :class="{ selected: ws.pane === 'message' }"
          @click="ws.pane = 'message'"
        >
          <Terminal />消息
        </button>
        <button
          v-if="result?.fields && object && dataKind === 'table'"
          @click="ws.preview(ws.current, object!, true)"
        >
          <Columns3 />设计表
        </button>
      </template>
      <div class="spacer" />
      <template v-if="tablePage || ws.pane === 'result'">
        <MongoOptions v-if="mongo" :key="ws.active" /><button
          v-else-if="remote"
          :title="
            ws.tab.fieldFilter
              ?.map((f) => [f.col, f.op, mask(f.value)].join(' '))
              .join(ws.tab.matchAny ? ' OR ' : ' AND ')
          "
          :disabled="!!ws.tab.running"
          @click="filters()"
          :aria-pressed="!!ws.tab.fieldFilter?.length"
        >
          条件{{ ws.tab.fieldFilter?.length || "" }}
        </button>
        <button
          v-if="tablePage && remote && result?.stable"
          @click="locate"
          title="按完整主键筛选"
        >
          定位
        </button>
        <button v-if="layout.hidden.length" @click="setColumn(0, 'reset')">
          恢复列
        </button>
        <div class="search">
          <Search /><input
            :placeholder="remote ? '页内查找' : '筛选结果'"
            type="search"
            aria-label="筛选结果"
            v-model="search"
          />
        </div>
        <button
          :title="commentsOn ? '隐藏字段注释' : '显示字段注释'"
          :aria-pressed="commentsOn"
          @click="toggle"
        >
          <MessageSquareText />
        </button>
        <button
          v-if="!ws.tab.group"
          :title="tablePage ? '刷新数据' : '重新执行'"
          :disabled="!!ws.tab.running"
          @click="ws.refresh()"
        >
          <RefreshCw /></button
        ><button :disabled="!result" title="复制结果" @click="copy">
          <Copy />
        </button>
        <button
          v-if="!exporting"
          :disabled="!result"
          title="导出 CSV"
          @click="exportMenu"
        >
          <Download />导出</button
        ><button v-else @click="cancelExport">
          取消导出 · {{ exported }} 行
        </button>
      </template>
    </div>
    <div
      class="notice"
      v-if="
        result &&
        (ws.tab.error || ws.tab.outdated || ws.tab.executedDoc !== ws.tab.text)
      "
    >
      {{
        ws.tab.error ||
        (ws.tab.outdated ? "其他操作可能改变了数据" : "SQL 已改动")
      }}
      · 保留 {{ ws.tab.executedAt }} 的结果
      <button
        v-if="!tablePage"
        @click="
          inspect(
            '上次执行 · ' + ws.current.profile.name,
            mask(ws.tab!.executed || ''),
          )
        "
      >
        查看语句
      </button>
    </div>
    <div v-if="ws.tab.running" class="empty">
      <Loader2 class="spin" />{{ tablePage ? "正在加载数据…" : "正在执行查询…"
      }}<button v-if="tablePage" @click="ws.cancel()">取消</button>
    </div>
    <div v-else-if="ws.tab.error && !result" class="empty failure">
      <CircleAlert />{{ ws.tab.error }}
    </div>
    <div v-else-if="!tablePage && ws.pane === 'message'" class="log">
      {{
        result
          ? "查询成功，耗时 " +
            ws.tab.ms +
            " ms，返回 " +
            result.rows.length +
            " 行。"
          : "等待执行查询。"
      }}{{
        ws.tab?.cursor
          ? " 可继续加载或完整导出。"
          : result?.more
            ? " 已达到预览上限，请缩小查询范围。"
            : ""
      }}
    </div>
    <div v-else-if="!result && tablePage" class="empty">
      <button @click="ws.refresh()">
        <RefreshCw />加载{{ OBJECT_TYPES[dataKind].title }}
      </button>
    </div>
    <div v-else-if="!result" class="empty">
      <Terminal />{{ shortcut("按 ⌘ Enter 执行查询") }}
    </div>
    <template v-else>
      <div
        class="grid"
        tabindex="0"
        @keydown="keyboard"
        @mousedown="
          ($event.currentTarget as HTMLElement).focus({ preventScroll: true })
        "
      >
        <vxe-table
          :key="ws.active + String(twoLines)"
          :header-cell-config="{ height: twoLines ? 52 : 35 }"
          height="100%"
          :data="data"
          @resizable-change="resizeColumn"
          size="small"
          border="full"
          show-overflow="title"
          :tooltip-config="{ mode: 'title' }"
          auto-resize
          :row-config="{ isHover: true, isCurrent: true, height: 35 }"
          empty-text="没有匹配的数据"
        >
          <vxe-column
            field="num"
            title="#"
            width="52"
            align="center"
            class-name="row-number"
          />
          <vxe-column
            v-for="j in visible"
            :key="columns[j] + '-' + j"
            :field="'c' + j"
            :title="columns[j]"
            :min-width="columns[j] === 'ordered_at' ? 190 : 120"
            :width="layout.widths[j]"
            :fixed="layout.fixed.includes(j) ? 'left' : undefined"
            :align="numeric(j) ? 'right' : 'left'"
          >
            <template #header>
              <div
                class="col-heading"
                @contextmenu.stop.prevent="headerMenu($event, j)"
                role="button"
                tabindex="0"
                @click="sort(j, $event.shiftKey)"
                @keydown.enter.stop="sort(j, $event.shiftKey)"
                :title="
                  [
                    columns[j],
                    result.columnTypes?.[j],
                    comment(columns[j], j),
                    'Shift 点击多列排序',
                  ]
                    .filter(Boolean)
                    .join(' · ')
                "
              >
                <span
                  >{{ columns[j] }}
                  <b v-if="!mongo">{{
                    sorts.find((s) => s.j === j)
                      ? (sorts.find((s) => s.j === j)?.desc ? "↓" : "↑") +
                        (sorts.length > 1
                          ? String(sorts.findIndex((s) => s.j === j) + 1)
                          : "")
                      : "↕"
                  }}</b></span
                ><small v-if="twoLines">{{
                  comment(columns[j], j) || " "
                }}</small>
              </div>
            </template>
            <template #default="{ row }">
              <div
                class="cell-value"
                :class="{ picked: picked(row.display, j) }"
                @mousedown="begin($event, row.display, j)"
                @mouseenter="extend(row.display, j)"
                @contextmenu.stop.prevent="cellMenu($event, row.sourceIndex, j)"
                @dblclick="
                  ws.current.profile.kind === 'redis'
                    ? redisValue?.show(row.c0)
                    : ws.current.profile.kind === 'mongo'
                      ? inspect('文档', row.c1)
                      : editor?.editCell(row.sourceIndex, j)
                "
              >
                <i v-if="row['c' + j] === null" class="null">NULL</i>
                <span
                  v-else-if="ws.tab.id === 'demo' && columns[j] === 'status'"
                  class="badge"
                  :data-state="row['c' + j]"
                  >{{ row["c" + j] }}</span
                >
                <span
                  v-else-if="ws.tab.id === 'demo' && columns[j] === 'amount'"
                  >{{
                    Number(row["c" + j]).toLocaleString("zh-CN", {
                      minimumFractionDigits: 2,
                    })
                  }}</span
                >
                <span v-else>{{ row["c" + j] }}</span>
              </div></template
            >
          </vxe-column>
          <vxe-column
            v-if="ws.current.profile.kind === 'redis'"
            title="操作"
            width="165"
            align="center"
          >
            <template #default="{ row }"
              ><button @click="redisValue?.show(row.c0)">详情</button>
              <button class="failure" @click="ws.requestDelete(row.c0)">
                <Trash2 />删除
              </button></template
            >
          </vxe-column></vxe-table
        >
      </div>
      <footer class="pages">
        <span v-if="stats" class="statistics">{{ stats }}</span>
        <span v-else
          >{{
            current.length
              ? "第 " +
                (offset + 1) +
                " – " +
                (offset + current.length) +
                " 行 · "
              : ""
          }}{{
            remote
              ? total == null
                ? "总数未统计"
                : "共 " + total + " 行"
              : (tablePage || result.more ? "已加载 " : "共 ") +
                indices.length +
                " 行"
          }}{{
            !remote && result.more && !ws.tab?.cursor ? "（预览截断）" : ""
          }}</span
        >
        <button
          v-if="ws.tab?.cursor"
          :disabled="!!ws.tab.running || exporting || !ws.canLoad(ws.tab)"
          @click="ws.loadMore(ws.tab)"
        >
          {{ ws.canLoad(ws.tab) ? "继续加载" : "预览已满，请完整导出" }}
        </button>
        <button v-if="remote && !mongo" @click="jump(page, true)">统计</button>
        <span v-if="remote && !result.stable" class="failure"
          >无主键，翻页顺序可能变化</span
        >
        <span class="spacer" />
        <select
          aria-label="每页行数"
          :value="pageSize"
          @change="resize(Number(($event.target as HTMLSelectElement).value))"
        >
          <option v-for="n in [20, 50, 100, 500]" :key="n" :value="n">
            {{ n }} 行 / 页
          </option>
        </select>
        <button title="首页" :disabled="page === 1" @click="jump(1)">«</button>
        <button title="上一页" :disabled="page <= 1" @click="jump(page - 1)">
          <ChevronLeft />
        </button>
        <input
          type="number"
          min="1"
          class="jump"
          aria-label="跳页"
          :value="page"
          @change="jump(Number(($event.target as HTMLInputElement).value))"
        />
        / {{ pages ?? "?" }}
        <button
          title="下一页"
          :disabled="
            remote
              ? !result.more
              : page >= (pages || 1) &&
                (!ws.tab || !!ws.tab.filter || !ws.canLoad(ws.tab) || exporting)
          "
          @click="jump(page + 1)"
        >
          <ChevronRight />
        </button>
        <button
          title="末页（先统计总数）"
          :disabled="!pages || page >= pages"
          @click="jump(pages!)"
        >
          »
        </button>
      </footer>
    </template>
    <a-modal v-model:open="showDetail" :title="inspectTitle" :footer="null"
      ><button v-if="json" @click="tree = !tree">
        {{ tree ? "查看 JSON" : "查看树形结构" }}
      </button>
      <div v-if="tree" class="detail">
        <JsonTree :value="json" label="文档" :depth="0" />
      </div>
      <pre v-else class="detail">{{ inspector }}</pre>
    </a-modal>
    <a-modal
      v-model:open="condition"
      title="整表筛选"
      ok-text="应用筛选"
      cancel-text="取消"
      @ok="apply()"
    >
      <div class="rules">
        <select v-model="any">
          <option :value="false">满足全部条件</option>
          <option :value="true">满足任一条件</option>
        </select>
        <div v-for="(f, i) in conditions" :key="i">
          <select v-model="f.col">
            <option v-for="c in columns" :key="c">{{ c }}</option>
          </select>
          <select v-model="f.op">
            <option
              v-for="op in [
                '=',
                '<>',
                '<',
                '>',
                '<=',
                '>=',
                'contains',
                'null',
                'notnull',
              ]"
              :key="op"
              :value="op"
            >
              {{
                op === "contains"
                  ? "包含"
                  : op === "null"
                    ? "为空"
                    : op === "notnull"
                      ? "非空"
                      : op
              }}
            </option>
          </select>
          <input
            aria-label="比较值"
            :disabled="f.op.endsWith('null')"
            v-model="f.value"
          /><button @click="conditions.splice(i, 1)">×</button>
        </div>
        <button @click="addRule()">＋ 添加条件</button
        ><button @click="apply(true)">清空筛选</button>
      </div>
    </a-modal>
    <RedisValue ref="redisValue" /><BatchEditor
      ref="batch"
      :ids="current"
      :cols="visible"
    /><ContextMenu ref="menu" /><TableEditor ref="editor" />
  </section>
</template>
<style scoped>
.remove-rows:not(:disabled) {
  color: var(--red);
}
.resultbar {
  overflow-x: auto;
  overflow-y: hidden;
  white-space: nowrap;
  flex-shrink: 0;
}
.resultbar > * {
  flex-shrink: 0;
}
.grid {
  outline: none;
  user-select: none;
}
.col-heading {
  cursor: pointer;
}
.col-heading b {
  color: var(--accent);
}
.picked,
.notice {
  background: var(--tint);
  color: var(--accent);
}
.statistics,
.notice {
  font-size: var(--small);
  padding: var(--sm) var(--pad);
}
.notice {
  overflow: auto;
  max-height: var(--head);
}
.notice button {
  margin-left: var(--pad);
  text-decoration: underline;
}
.jump,
.rules select,
.rules input {
  color: var(--ink);
  border: 1px solid var(--line);
  background: var(--bg);
  border-radius: var(--sm);
  padding: var(--sm);
  min-width: 0;
}
.jump {
  width: calc(var(--xl) * 3);
  text-align: center;
}
.detail {
  white-space: pre-wrap;
  word-break: break-all;
  user-select: text;
  max-height: 60vh;
  overflow: auto;
}
.rules > div {
  display: grid;
  grid-template-columns: 1fr auto 1fr auto;
  gap: var(--gap);
  margin-block: var(--pad);
}
.rules button {
  color: var(--accent);
  margin-right: var(--pad);
}

.data-title {
  display: flex;
  align-items: center;
  gap: var(--gap);
  padding-inline: var(--gap);
  color: var(--ink);
  white-space: nowrap;
}
.data-title svg {
  color: var(--accent);
}

.col-heading {
  display: inline-flex;
  flex-direction: column;
  max-width: 100%;
  vertical-align: middle;
  line-height: var(--xl);
}
.col-heading span,
.col-heading small,
.cell-value {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.col-heading small {
  color: var(--secondary);
  font-size: var(--small);
  font-weight: 400;
}
.cell-value {
  line-height: var(--row);
  min-height: var(--row);
}
.resultbar button.selected {
  height: 100%;
  border-radius: 0;
}
.resultbar button[aria-pressed="true"] {
  color: var(--accent);
}
</style>
