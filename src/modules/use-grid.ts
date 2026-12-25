import { h, ref, computed, watch, onBeforeUnmount } from "vue";
import { Modal, message } from "ant-design-vue";
import { useWorkspace } from "../stores/workspace";
import { desktop, api, exportCsv, type Result } from "../api/client";
import { displayResult } from "../api/privacy";
import { resultCell } from "../api/sql";
import { copyText } from "../api/clipboard";

type Point = { row: number; col: number };
type Layout = {
  order: number[];
  hidden: number[];
  fixed: number[];
  widths: Record<number, number>;
  comments?: boolean;
};
const blank = (): Layout => ({ order: [], hidden: [], fixed: [], widths: {} });
const collator = new Intl.Collator("zh-CN");
const numericTypes =
  /^(tinyint|smallint|mediumint|integer|bigint|int\d*|real|float\d*|double|numeric|decimal|money)\b/i;
function compare(a: string | null, b: string | null, numeric: boolean) {
  if (a === b) return 0;
  if (a === null || b === null) return a === null ? -1 : 1;
  if (numeric) {
    if (/^-?\d+$/.test(a) && /^-?\d+$/.test(b)) {
      const x = BigInt(a),
        y = BigInt(b);
      return x < y ? -1 : x > y ? 1 : 0;
    }
    if (Number.isFinite(+a) && Number.isFinite(+b)) return +a - +b;
  }
  return collator.compare(a, b);
}
export function useGrid() {
  const ws = useWorkspace();
  const result = computed(() => ws.tab?.result);
  const remote = computed(() => !!ws.tab && ws.paging(ws.tab));
  const search = computed({
    get: () => ws.tab?.filter ?? "",
    set: (value) => {
      if (ws.tab) {
        ws.tab.selection = undefined;
        ws.tab.filter = value;
        if (!remote.value) ws.tab.page = 1;
      }
    },
  });
  const page = computed(() => ws.tab?.page || 1),
    pageSize = computed(() => ws.tab?.size || 50);
  const offset = computed(() => (page.value - 1) * pageSize.value);
  const sorts = computed(() => ws.tab?.sorts || []);
  const numeric = (j: number) =>
    numericTypes.test(result.value?.columnTypes?.[j] || "");
  const columns = computed(() => result.value?.columns || []);
  const storedKey = computed(() =>
    ws.tab?.view === "data" ? "grid-v1:" + ws.tab.id + ":" + ws.tab.object : "",
  );
  const layout = ref<Layout>(blank());
  watch(
    [storedKey, () => ws.active],
    () => {
      layout.value = blank();
      if (storedKey.value)
        try {
          layout.value =
            JSON.parse(localStorage.getItem(storedKey.value) || "null") ||
            blank();
        } catch {
          layout.value = blank();
        }
    },
    { immediate: true },
  );
  function save() {
    if (storedKey.value)
      localStorage.setItem(storedKey.value, JSON.stringify(layout.value));
  }
  const visible = computed(() => {
    const { order, hidden, fixed } = layout.value;
    return [...new Set([...order, ...columns.value.map((_, i) => i)])]
      .filter((i) => i >= 0 && i < columns.value.length && !hidden.includes(i))
      .sort((a, b) => Number(fixed.includes(b)) - Number(fixed.includes(a)));
  });
  function setColumn(j: number, op: string) {
    const v = layout.value;
    if (op === "reset") layout.value = blank();
    if (op === "hide" && visible.value.length > 1) v.hidden.push(j);
    if (op === "show") v.hidden = v.hidden.filter((i) => i !== j);
    if (op === "pin")
      v.fixed = v.fixed.includes(j)
        ? v.fixed.filter((i) => i !== j)
        : [...v.fixed, j];
    if (op === "left" || op === "right") {
      const a = [...visible.value];
      const i = a.indexOf(j),
        k = i + (op === "left" ? -1 : 1);
      if (i >= 0 && k >= 0 && k < a.length) {
        a.splice(i, 1);
        a.splice(k, 0, j);
        v.order = a;
      }
    }
    if (op === "fit") {
      const max = Math.max(
        ...[
          columns.value[j],
          result.value?.comments?.[j],
          ...(result.value?.rows || []).map((r) => r[j]),
        ].map((s) =>
          Array.from(s || "").reduce(
            (n, c) => n + (c.charCodeAt(0) > 255 ? 2 : 1),
            0,
          ),
        ),
      );
      v.widths[j] = Math.min(560, Math.max(96, max * 8 + 44));
    }
    save();
    clear();
  }
  const indices = computed(() => {
    const rows = result.value?.rows || [];
    const term = search.value.toLowerCase();
    const ids = rows
      .map((_, i) => i)
      .filter(
        (i) => !term || rows[i].some((v) => v?.toLowerCase().includes(term)),
      );
    if (!remote.value && sorts.value.length)
      ids.sort((a, b) => {
        for (const { j, desc } of sorts.value) {
          const cmp = compare(rows[a][j], rows[b][j], numeric(j));
          if (cmp) return desc ? -cmp : cmp;
        }
        return a - b;
      });
    return ids;
  });
  const current = computed(() =>
    remote.value
      ? indices.value
      : indices.value.slice(offset.value, offset.value + pageSize.value),
  );
  const total = computed(() =>
    remote.value ? ws.tab?.total : indices.value.length,
  );
  const pages = computed(() =>
    total.value == null
      ? undefined
      : Math.max(1, Math.ceil(total.value / pageSize.value)),
  );
  const data = computed(() =>
    current.value.map((id, i) =>
      Object.fromEntries([
        ["num", i + offset.value + 1],
        ["sourceIndex", id],
        ["display", i],
        ...result.value!.rows[id].map((v, j) => ["c" + j, v]),
      ]),
    ),
  );
  function jump(n: number, count = false) {
    const t = ws.tab;
    if (!t || t.running || !Number.isSafeInteger(n) || n < 1) return;
    if (
      !remote.value &&
      pages.value === page.value &&
      n === page.value + 1 &&
      !t.filter &&
      ws.canLoad(t)
    ) {
      void ws.loadMore(t, true);
      return;
    }
    t.selection = undefined;
    t.page = Math.min(n, pages.value ?? 10000000);
    clear();
    if (remote.value) {
      t.count = count;
      void ws.refresh();
    }
  }
  function resize(n: number) {
    if (ws.tab && !ws.tab.running) {
      ws.tab.size = n;
      jump(1);
    }
  }
  function sort(j: number, multi: boolean) {
    if (!ws.tab || ws.tab.running || ws.current.profile.kind === "mongo")
      return;
    const old = sorts.value.find((v) => v.j === j);
    const next = multi ? sorts.value.filter((v) => v.j !== j) : [];
    if (!old?.desc) next.push({ j, desc: !!old });
    ws.tab.sorts = next;
    jump(1);
  }
  const condition = ref(false),
    conditions = ref<{ col: string; op: string; value: string }[]>([]),
    any = ref(false);
  function locate() {
    const keys = result.value?.fields?.filter((f) => f.primary) ?? [];
    if (!keys.length) return;
    conditions.value = keys.map((f) => ({ col: f.name, op: "=", value: "" }));
    any.value = false;
    condition.value = true;
  }
  function addRule(col = columns.value[0], op = "=", value = "") {
    conditions.value.push({ col, op, value });
  }
  function filters(col?: string, op?: string, value?: string) {
    conditions.value = (ws.tab?.fieldFilter || []).map((f) => ({ ...f }));
    any.value = !!ws.tab?.matchAny;
    if (col || !conditions.value.length) addRule(col, op, value);
    condition.value = true;
  }
  function apply(reset = false) {
    if (!ws.tab || ws.tab.running) return;
    ws.tab.fieldFilter = reset ? [] : conditions.value.map((f) => ({ ...f }));
    ws.tab.matchAny = any.value;
    ws.tab.total = undefined;
    ws.tab.filter = "";
    condition.value = false;
    jump(1);
  }
  const start = ref<Point>(),
    end = ref<Point>(),
    drag = ref(false);
  function clear() {
    start.value = end.value = undefined;
    drag.value = false;
  }
  function finish() {
    drag.value = false;
  }
  window.addEventListener("mouseup", finish);
  onBeforeUnmount(() => window.removeEventListener("mouseup", finish));
  watch(
    [result, search, () => ws.active],
    () => {
      clear();
      const t = ws.tab,
        r = result.value;
      if (!t || !r) return;
      if (t.locate) {
        const { keys, column } = t.locate;
        t.locate = undefined;
        const id = r.rows.findIndex((row) =>
          Object.entries(keys).every(
            ([k, v]) => row[r.columns.indexOf(k)] === v,
          ),
        );
        if (id < 0) {
          message.info("修改后的记录已移出本页或不再符合条件");
          return;
        }
        if (t.filter && !indices.value.includes(id)) {
          t.filter = "";
          message.info("记录不再匹配，已清除页内搜索并定位");
        }
        const row = current.value.indexOf(id),
          col = columns.value.indexOf(column);
        if (row >= 0 && col >= 0) t.selection = { row, col };
      }
      if (
        t.selection &&
        t.selection.row < current.value.length &&
        visible.value.includes(t.selection.col)
      ) {
        start.value = { ...t.selection };
        end.value = { ...t.selection };
      }
    },
    { immediate: true },
  );
  watch(end, (p) => {
    if (ws.tab && p) ws.tab.selection = { ...p };
  });
  const rectangle = computed(() => {
    const a = start.value,
      b = end.value;
    if (!a || !b) return;
    const i = visible.value.indexOf(a.col),
      k = visible.value.indexOf(b.col);
    return {
      top: Math.min(a.row, b.row),
      bottom: Math.max(a.row, b.row),
      cols: visible.value.slice(Math.min(i, k), Math.max(i, k) + 1),
    };
  });
  function picked(row: number, col: number) {
    const r = rectangle.value;
    return !!r && row >= r.top && row <= r.bottom && r.cols.includes(col);
  }
  function begin(e: MouseEvent, row: number, col: number) {
    if (e.button !== 0) return;
    drag.value = true;
    if (!e.shiftKey || !start.value) start.value = { row, col };
    end.value = { row, col };
  }
  function extend(row: number, col: number) {
    if (drag.value) end.value = { row, col };
  }
  function entire(row?: number, col?: number) {
    if (!current.value.length) return;
    start.value = { row: row ?? 0, col: col ?? visible.value[0] };
    end.value = {
      row: row ?? current.value.length - 1,
      col: col ?? visible.value.at(-1)!,
    };
  }
  const block = computed(() => {
    const r = rectangle.value;
    if (!r || !result.value) return [];
    return current.value
      .slice(r.top, r.bottom + 1)
      .map((i) => r.cols.map((j) => result.value!.rows[i][j]));
  });
  const stats = computed(() => {
    const a = block.value.flat();
    if (!a.length) return "";
    const values = block.value.flatMap((row) =>
      row.filter((_, i) => numeric(rectangle.value!.cols[i])),
    );
    const v = values
      .filter(
        (x) => x !== null && x.trim() !== "" && Number.isFinite(Number(x)),
      )
      .map(Number);
    const sum = v.reduce((s, x) => s + x, 0);
    const integers = values.filter(
      (x): x is string => x != null && /^-?\d+$/.test(x),
    );
    if (integers.length > 0 && integers.length === v.length) {
      const exact = integers.reduce((s, x) => s + BigInt(x), 0n),
        n = BigInt(integers.length);
      return (
        "已选 " +
        a.length +
        " · 和 " +
        exact +
        " · 均值 " +
        (exact % n === 0n ? String(exact / n) : exact + "/" + n)
      );
    }
    return (
      "已选 " +
      a.length +
      (v.length
        ? " · 和 " +
          Number(sum.toPrecision(12)) +
          " · 均值 " +
          Number((sum / v.length).toPrecision(8))
        : "")
    );
  });
  function selection(format: string) {
    if (!rectangle.value) return;
    const names = rectangle.value.cols.map((j) => columns.value[j]),
      rows = block.value;
    if (format === "json")
      return copyText(JSON.stringify({ columns: names, rows }, null, 2));
    if (format === "sql") {
      if (!ws.tab?.object) return;
      const q =
        ws.current.profile.kind === "mysql" ? String.fromCharCode(96) : '"';
      const quote = (s: string) => q + s.replaceAll(q, q + q) + q;
      const name = ws.tab.object.split(".").map(quote).join(".");
      if (
        rows.some((row) =>
          row.some(
            (v) =>
              v?.includes("\\") || v?.includes("****") || v?.includes("\0"),
          ),
        )
      )
        return message.warning("包含脱敏值或特殊转义，不能生成 INSERT");
      return copyText(
        rows
          .map(
            (r) =>
              "INSERT INTO " +
              name +
              " (" +
              names.map(quote).join(", ") +
              ") VALUES (" +
              r
                .map((v) =>
                  v === null ? "NULL" : "'" + v.replaceAll("'", "''") + "'",
                )
                .join(", ") +
              ");",
          )
          .join("\n"),
      );
    }
    return copyText(
      (format === "headers" ? [names, ...rows] : rows)
        .map((r) => r.map((v) => resultCell(v)).join("\t"))
        .join("\n"),
    );
  }
  const exporting = ref(false);
  const exported = ref(0);
  let aborted = false,
    fetching = "";
  function cancelExport() {
    aborted = true;
    if (fetching) void api("cancel", { requestId: fetching }).catch(() => {});
  }
  onBeforeUnmount(cancelExport);
  watch(() => ws.tab, cancelExport);
  async function download(scope: string) {
    const r = result.value,
      t = ws.tab;
    if (!r || !t || exporting.value) return;
    exporting.value = true;
    aborted = false;
    exported.value = 0;
    let stream = "",
      consumed = false;
    const write = (action: string, text = "") =>
      api<string>("csv_stream", { id: stream, action, text });
    try {
      let cols = visible.value,
        rows = (scope === "page" ? current.value : indices.value).map(
          (i) => r.rows[i],
        );
      if (scope === "selection" && rectangle.value) {
        cols = rectangle.value.cols;
        rows = current.value
          .slice(rectangle.value.top, rectangle.value.bottom + 1)
          .map((i) => r.rows[i]);
      }
      const fullQuery = scope === "cursor";
      if (fullQuery || (scope === "all" && remote.value)) {
        if (fullQuery) {
          if (t.running || !t.cursor) throw Error("请等待查询完成");
          t.streaming = true;
        }
        if (!fullQuery && !r.stable)
          throw Error("没有稳定主键，无法保证跨页导出顺序");
        if (!fullQuery && t.filter)
          throw Error("请清空页内搜索后使用服务端筛选");
        const params = JSON.parse(ws.browseArgs(t, 1, 500));
        params.count = false;
        const render = (values: (string | null)[], data = true) =>
          cols
            .map((j) => resultCell(values[j], "csv", data && numeric(j)))
            .join(",");
        for (; ; params.page++) {
          if (aborted || ws.tab !== t || t.result !== r) return;
          fetching = crypto.randomUUID();
          // 游标只有一次读取机会。已显示的行也按 500 行拆开，避免大 IPC 包。
          const start = (params.page - 1) * 500;
          const page = fullQuery
            ? start < r.rows.length
              ? { ...r, rows: r.rows.slice(start, start + 500), more: true }
              : await ws.nextBatch(t, fetching)
            : displayResult(
                await api<Result>("execute", {
                  id: t.id,
                  action: "browse",
                  requestId: fetching,
                  text: JSON.stringify(params),
                }),
              );
          if (fullQuery && start >= r.rows.length) consumed = true;
          fetching = "";
          if (aborted || ws.tab !== t || t.result !== r) return;
          if (
            (!fullQuery && !page.stable) ||
            page.columns.join("\0") !== r.columns.join("\0") ||
            (page.more && !page.rows.length)
          )
            throw Error("表结构或分页已变化，请重试");
          const lines = page.rows.map((row) => render(row));
          if (!stream) {
            lines.unshift("\uFEFF" + render(r.columns, false));
            const ok = await new Promise<boolean>((resolve) =>
              Modal.confirm({
                title:
                  (fullQuery ? "导出完整查询结果 · " : "导出全部匹配数据 · ") +
                  cols.length +
                  " 列",
                content: h("div", [
                  fullQuery
                    ? "按 SQL 原顺序导出可见列，忽略页内查找与排序。读取后续数据后游标将结束，如需再次加载请重新运行查询。"
                    : "分批读取，期间数据变化可能导致重复或遗漏。请选择新文件名。",
                  h(
                    "pre",
                    {
                      style: {
                        whiteSpace: "pre-wrap",
                        overflowWrap: "anywhere",
                      },
                    },
                    lines
                      .slice(0, 4)
                      .map((s) => s.slice(0, 160))
                      .join("\n"),
                  ),
                ]),
                okText: "选择文件",
                cancelText: "取消",
                onOk: () => {
                  resolve(true);
                },
                onCancel: () => {
                  resolve(false);
                },
              }),
            );
            if (!ok || aborted) return;
            stream = await write("begin");
            if (!stream) return;
          }
          if (aborted || ws.tab !== t || t.result !== r) return;
          await write("append", lines.join("\r\n") + "\r\n");
          exported.value += page.rows.length;
          if (!page.more) break;
        }
        if (aborted || ws.tab !== t || t.result !== r) return;
        await write("finish");
        stream = "";
        message.success("已导出 " + exported.value + " 行");
        return;
      }
      if (desktop) {
        const preview = [
          cols.map((j) => r.columns[j]),
          ...rows.slice(0, 3).map((row) => cols.map((j) => row[j])),
        ]
          .map((row, i) =>
            row
              .map((v, j) => resultCell(v, "csv", !!i && numeric(cols[j])))
              .join(",")
              .slice(0, 160),
          )
          .join("\n");
        const ok = await new Promise<boolean>((resolve) =>
          Modal.confirm({
            title: "导出 " + rows.length + " 行、" + cols.length + " 列？",
            content: h("div", [
              '空值为 \\N，空字符串为 ""。预览前 3 行',
              h(
                "pre",
                { style: { whiteSpace: "pre-wrap", overflowWrap: "anywhere" } },
                preview,
              ),
            ]),
            okText: "选择文件",
            cancelText: "取消",
            onOk: () => {
              resolve(true);
            },
            onCancel: () => {
              resolve(false);
            },
          }),
        );
        if (!ok || ws.tab !== t || t.result !== r) return;
      }
      if (
        await exportCsv({
          columnTypes: cols.map((j) => (numeric(j) ? "numeric" : "text")),
          columns: cols.map((j) => r.columns[j]),
          rows: rows.map((r) => cols.map((j) => r[j])),
        })
      )
        message.success("已导出 " + rows.length + " 行");
    } catch (e) {
      message.error(String(e));
    } finally {
      if (scope === "cursor") {
        t.streaming = false;
        if (consumed) ws.releaseCursor(t);
      }
      fetching = "";
      if (stream) await write("cancel").catch(() => {});
      exporting.value = false;
    }
  }
  return {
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
  };
}
