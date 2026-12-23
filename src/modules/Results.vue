<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { message } from "ant-design-vue";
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
import { useWorkspace } from "../stores/workspace";
import { exportCsv } from "../api/client";
import ContextMenu from "./ContextMenu.vue";
import TableEditor from "./TableEditor.vue";
import { copyText } from "../api/clipboard";
const menu = ref<InstanceType<typeof ContextMenu>>(),
  editor = ref<InstanceType<typeof TableEditor>>();
const ws = useWorkspace(),
  search = ref(ws.tab?.view === "data" ? (ws.tab.filter ?? "") : ""),
  page = ref(1),
  pageSize = ref(50);
const result = computed(() => ws.tab?.result);
const filtered = computed(
  () =>
    result.value?.rows.filter(
      (row) =>
        !search.value ||
        row.some((v) => v?.toLowerCase().includes(search.value.toLowerCase())),
    ) ?? [],
);
const pages = computed(() =>
  Math.max(1, Math.ceil(filtered.value.length / pageSize.value)),
);
const offset = computed(() => (page.value - 1) * pageSize.value);
const sourceIndices = computed(
  () => new Map(result.value?.rows.map((row, i) => [row, i])),
);
const data = computed(() =>
  filtered.value
    .slice(offset.value, offset.value + pageSize.value)
    .map((row, i) =>
      Object.fromEntries([
        ["num", i + 1 + offset.value],
        ["sourceIndex", sourceIndices.value.get(row)],
        ...row.map((v, j) => ["c" + j, v]),
      ]),
    ),
);
watch([() => ws.active, result], () => {
  menu.value?.close();

  search.value = "";
  page.value = 1;
});
watch(search, (value) => {
  if (ws.tab?.view === "data") ws.tab.filter = value;
});
watch([search, pageSize], () => (page.value = 1));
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
const tablePage = computed(() => ws.tab?.view === "data");
const object = computed(() => ws.tab?.object ?? result.value?.object);
const twoLines = computed(
  () => ws.showComments && result.value?.columns.some(comment),
);
function headerMenu(e: MouseEvent, col: string) {
  menu.value?.show(e, [
    { label: "复制字段名", run: () => copyText(col) },
    {
      label: ws.showComments ? "隐藏注释" : "显示注释",
      run: ws.toggleComments,
    },
  ]);
}
function cellMenu(e: MouseEvent, i: number, j: number) {
  const r = result.value;
  if (!r) return;
  const row = r.rows[i],
    enabled = editor.value?.canEdit(i, j);
  menu.value?.show(e, [
    { label: "复制值", run: () => copyText(row[j] ?? "NULL") },
    {
      label: "复制行",
      run: () => copyText(row.map((v) => v ?? "NULL").join("\t")),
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
  ]);
}
function width(col: string) {
  return col === "ordered_at"
    ? 190
    : col === "文档"
      ? 450
      : col === "region"
        ? 90
        : col === "customer"
          ? 142
          : 120;
}
async function download() {
  if (!result.value) return;
  try {
    if (await exportCsv({ ...result.value, rows: filtered.value }))
      message.success("已导出筛选结果");
  } catch {
    message.error("导出失败，请检查写入权限");
  }
}
async function copy() {
  if (!result.value) return;
  try {
    await navigator.clipboard.writeText(
      [result.value.columns, ...filtered.value]
        .map((row) => row.join("\t"))
        .join("\n"),
    );
    message.success("已复制结果");
  } catch {
    message.error("剪贴板不可用");
  }
}
</script>
<template>
  <section v-if="ws.tab" class="results">
    <div class="resultbar">
      <template v-if="tablePage">
        <strong class="data-title"><Table2 />表数据</strong>
        <span class="rule" />
        <button @click="ws.preview(ws.current, ws.tab.object!, true)">
          <Columns3 />设计表
        </button>
        <span class="muted" v-if="result">{{
          ws.canDesign &&
          result.versions &&
          result.fields?.some((f) => f.editable)
            ? "可编辑"
            : "只读"
        }}</span>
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
          v-if="result?.fields && object"
          @click="ws.preview(ws.current, object!, true)"
        >
          <Columns3 />设计表
        </button>
      </template>
      <div class="spacer" />
      <template v-if="tablePage || ws.pane === 'result'">
        <div class="search">
          <Search /><input
            placeholder="筛选结果"
            type="search"
            aria-label="筛选结果"
            v-model="search"
          />
        </div>
        <button
          :title="ws.showComments ? '隐藏字段注释' : '显示字段注释'"
          :aria-pressed="ws.showComments"
          @click="ws.toggleComments"
        >
          <MessageSquareText />
        </button>
        <button
          :title="tablePage ? '刷新数据' : '重新执行'"
          :disabled="!!ws.tab.running"
          @click="ws.refresh()"
        >
          <RefreshCw /></button
        ><button :disabled="!result" title="复制结果" @click="copy">
          <Copy />
        </button>
        <button :disabled="!result" title="导出 CSV" @click="download">
          <Download />导出
        </button>
      </template>
    </div>
    <div v-if="ws.tab.running" class="empty">
      <Loader2 class="spin" />{{ tablePage ? "正在加载数据…" : "正在执行查询…"
      }}<button v-if="tablePage" @click="ws.cancel()">取消</button>
    </div>
    <div v-else-if="ws.tab.error" class="empty failure">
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
      }}{{ result?.more ? " 已达到预览上限，请缩小查询范围。" : "" }}
    </div>
    <div v-else-if="!result && tablePage" class="empty">
      <button @click="ws.refresh()"><RefreshCw />加载表数据</button>
    </div>
    <div v-else-if="!result" class="empty"><Terminal />按 ⌘ Enter 执行查询</div>
    <template v-else>
      <div class="grid">
        <vxe-table
          :key="ws.active + String(twoLines)"
          :header-cell-config="{ height: twoLines ? 52 : 35 }"
          height="100%"
          :data="data"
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
            v-for="(col, j) in result.columns"
            :key="j + '-' + col"
            :field="'c' + j"
            :title="col"
            :min-width="width(col)"
            :align="col === 'amount' ? 'right' : 'left'"
            :resizable="true"
            sortable
            :sort-type="col === 'amount' ? 'number' : 'auto'"
          >
            <template #header>
              <div
                class="col-heading"
                @contextmenu.stop.prevent="headerMenu($event, col)"
                :title="[col, comment(col, j)].filter(Boolean).join(' · ')"
              >
                <span>{{ col }}</span><small v-if="twoLines">{{
                  comment(col, j) || " "
                }}</small>
              </div>
            </template>
            <template #default="{ row }">
              <div
                class="cell-value"
                @contextmenu.stop.prevent="cellMenu($event, row.sourceIndex, j)"
                @dblclick="editor?.editCell(row.sourceIndex, j)"
              >
                <i v-if="row['c' + j] === null" class="null">NULL</i>
                <span
                  v-else-if="ws.tab.id === 'demo' && col === 'status'"
                  class="badge"
                  :data-state="row['c' + j]"
                  >{{ row["c" + j] }}</span
                >
                <span v-else-if="ws.tab.id === 'demo' && col === 'amount'">{{
                  Number(row["c" + j]).toLocaleString("zh-CN", {
                    minimumFractionDigits: 2,
                  })
                }}</span>
                <span v-else>{{ row["c" + j] }}</span>
              </div></template
            >
          </vxe-column>
          <vxe-column
            v-if="ws.current.profile.kind === 'redis'"
            title="操作"
            width="105"
            align="center"
          >
            <template #default="{ row }"
              ><button class="failure" @click="ws.requestDelete(row.c0)">
                <Trash2 />删除
              </button></template
            >
          </vxe-column></vxe-table
        >
      </div>
      <footer class="pages">
        <span
          >{{
            filtered.length
              ? "第 " +
                (offset + 1) +
                " – " +
                Math.min(offset + pageSize, filtered.length) +
                " 行 · "
              : ""
          }}{{ tablePage ? "已加载" : "共" }} {{ filtered.length }} 行{{
            result.more ? "（预览截断）" : ""
          }}</span
        ><span class="spacer" />
        <select aria-label="每页行数" v-model="pageSize">
          <option v-for="n in [20, 50, 100, 500]" :key="n" :value="n">
            {{ n }} 行 / 页
          </option>
        </select>
        <button :disabled="page <= 1" title="上一页" @click="page--">
          <ChevronLeft /></button
        >{{ page }} / {{ pages
        }}<button :disabled="page >= pages" title="下一页" @click="page++">
          <ChevronRight />
        </button>
      </footer>
    </template>
    <ContextMenu ref="menu" /><TableEditor ref="editor" />
  </section>
</template>
<style scoped>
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
