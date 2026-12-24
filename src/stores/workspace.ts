import { useOps, type Inventory } from "./ops";
import { codeOnly } from "../api/sql";
import { changed, type Definition } from "../api/schema";
import { mask, displayResult } from "../api/privacy";
import { computed, ref, reactive } from "vue";
import { defineStore } from "pinia";
import { message } from "ant-design-vue";
import {
  api,
  demo,
  desktop,
  typeOf,
  type Connection,
  type Result,
} from "../api/client";
import { examples, tables } from "../api/demo";
import { runDemo } from "../api/sandbox";

export type CloseScope = "current" | "others" | "left" | "right" | "all";
interface TabTarget {
  view: "query" | "data" | "design";
  object?: string;
  previewObject?: string;
}
interface Draft extends TabTarget {
  initial: string;
  id: string;
  name: string;
  text: string;
  index: number;
}
export interface Tab extends TabTarget {
  initial: string;
  key: string;
  id: string;
  name: string;
  text: string;
  selection?: { row: number; col: number };
  locate?: { keys: Record<string, string>; column: string };
  loaded?: Pick<
    Tab,
    "page" | "size" | "fieldFilter" | "sorts" | "total" | "matchAny"
  >;
  result?: Result;
  group?: Result[];
  groupIndex?: number;
  mongo?: { projection: Record<string, number>; sort: Record<string, number> };
  executed?: string;
  executedAt?: string;
  executedDoc?: string;
  outdated?: boolean;
  total?: number;
  count?: boolean;
  page?: number;
  size?: number;
  sorts?: { j: number; desc: boolean }[];
  pinned?: boolean;
  fieldFilter?: { col: string; op: string; value: string }[];
  matchAny?: boolean;

  error?: string;
  ms: number;
  running?: string;
  stale?: boolean;
  filter?: string;
  selectedField?: string;
  schemaDraft?: Definition[];
}
interface Log {
  id: string;
  text: string;
  time: string;
  ms: number;
  ok: boolean;
}
interface Catalog {
  objects: string[];
  truncated?: boolean;
  views?: string[];
  otherObjects?: string[];
  paging?: boolean;
  version: string;
}
export const useWorkspace = defineStore("workspace", () => {
  const hub = useOps();
  const status = reactive<Record<string, string>>({});
  const saved = ref<Connection[]>([]);
  const connections = computed(() => [...saved.value, demo]);
  const drivers = ref<string[]>([]);
  const catalogs = reactive<Record<string, Catalog>>({
    demo: {
      objects: tables,
      views: ["order_items", "shipments"],
      version: "SQLite · 内存示例",
    },
  });
  // JDBC 只请求 TABLE / VIEW。驱动未给类型时保留为其他对象，避免把它当作表。
  const objectTypes = computed(() => {
    const byConnection = new Map<
      string,
      Map<string, "table" | "view" | "other">
    >();
    for (const [id, catalog] of Object.entries(catalogs)) {
      if (!catalog.views) continue;
      const types = new Map<string, "table" | "view" | "other">();
      for (const name of catalog.objects) types.set(name, "table");
      for (const name of catalog.views) types.set(name, "view");
      for (const name of catalog.otherObjects ?? []) types.set(name, "other");
      byConnection.set(id, types);
    }
    return byConnection;
  });
  function objectKind(id: string, name: string) {
    return objectTypes.value.get(id)?.get(name) ?? "other";
  }
  function tabObject(t: Tab) {
    return t.view === "query"
      ? t.text === t.initial
        ? t.previewObject
        : undefined
      : t.object;
  }
  const pendingModal = ref(false),
    rename = ref(""),
    findTabs = ref(false);
  const loading = ref<string[]>([]);
  const danger = ref<{ connection: Connection; key?: string }>();
  function requestDelete(key?: string) {
    const c = current.value;
    const allowed =
      c.profile.kind === "redis" &&
      ["", "default"].includes(c.profile.username) &&
      key &&
      mask(key) === key &&
      !key.includes("****") &&
      !/[\x00-\x1F\x7f*?\[\]\uFFFD]/.test(key) &&
      new TextEncoder().encode(key).length <= 512;
    danger.value = { connection: c, key: allowed ? key : undefined };
  }
  function dirtyTab(t: Tab) {
    return (
      t.initial !== t.text ||
      !!t.schemaDraft?.some((f, i) => changed(t.result?.definitions?.[i], f))
    );
  }
  function invalidate(id: string, object?: string) {
    for (const t of tabs.value.filter((t) => t.id === id)) {
      // 保留未保存的结构草稿，提交时由后端核对版本，不用外部刷新覆盖用户输入。
      if (t.view === "design" && dirtyTab(t)) continue;
      if (
        catalogs[id] &&
        t.result &&
        (t.view === "query" || (object && t.object !== object))
      ) {
        t.outdated = true;
        continue;
      }
      t.schemaDraft = undefined;
      // 只在用户再次选中已打开的表页时读取失效内容。更换目标后不自动读新库。
      t.stale = !!catalogs[id] && t.view !== "query" && !!t.result;
      if (!catalogs[id]) {
        t.loaded = t.selection = t.locate = t.group = undefined;
        t.mongo = undefined;
        t.filter = undefined;
        t.executed = undefined;
        t.executedDoc = undefined;
        t.fieldFilter = [];
        t.sorts = [];
        t.page = 1;
        t.selectedField = undefined;
      }
      t.result = undefined;
      t.ms = 0;
      t.error = "";
    }
    const c = saved.value.find((c) => c.id === id);
    if (c && catalogs[id]) void connect(c);
  }
  const login = ref<Connection>();
  const tabs = ref<Tab[]>([]);
  const active = ref("");
  const tab = computed(() => tabs.value.find((t) => t.key === active.value));
  const lastId = ref("demo");
  const closed = ref<Draft[]>([]);
  const prompt = ref<{
    count: number;
    dirty: number;
    running: number;
    disconnect?: string;
    remove: boolean;
  }>();
  let confirmAction: (() => void) | undefined;
  let sequence = 1;
  const current = computed(
    () =>
      connections.value.find((c) => c.id === (tab.value?.id ?? lastId.value)) ??
      demo,
  );
  const history = ref<Log[]>([]);
  const dark = ref(localStorage.getItem("theme") === "dark");
  const showComments = ref(localStorage.getItem("showComments") !== "false");
  function toggleComments() {
    showComments.value = !showComments.value;
    localStorage.setItem("showComments", String(showComments.value));
  }
  const canDesign = computed(
    () =>
      !!tab.value?.result?.design &&
      !tab.value.outdated &&
      !tab.value.error &&
      !tab.value.running &&
      (tab.value.view === "design"
        ? tab.value.result.object === tab.value.object
        : tab.value.executed === tab.value.text.trim()),
  );
  const pane = ref<"result" | "message">("result");
  const controllers = new Map<string, AbortController>();
  const busy = (id: string) => loading.value.includes(id);
  function theme() {
    dark.value = !dark.value;
    localStorage.setItem("theme", dark.value ? "dark" : "light");
  }
  async function inventory() {
    if (!desktop) return;
    try {
      const res = await api<{
        profiles: Connection[];
        drivers: string[];
        ops?: Inventory;
      }>("inventory");
      if (res.ops) hub.state = res.ops;
      saved.value = res.profiles;
      drivers.value = res.drivers;
    } catch (e) {
      message.error(String(e));
    }
  }
  function create(
    id: string,
    name?: string,
    text?: string,
    target: TabTarget = { view: "query" },
  ) {
    const c = connections.value.find((c) => c.id === id);
    if (!c) return;
    const kind = typeOf(c);
    const defaultText =
      kind === "redis"
        ? "*"
        : kind === "mongo"
          ? (catalogs[id]?.objects[0] ?? "") + "\n{}"
          : kind === "dm"
            ? "SELECT 1 FROM DUAL;"
            : "SELECT 1;";
    const key = crypto.randomUUID();
    tabs.value.push({
      ...target,
      key,
      id,
      name: name ?? "查询 " + ++sequence,
      initial: text ?? defaultText,
      text: text ?? defaultText,
      ms: 0,
    });
    hub.database(id);
    active.value = key;
    pane.value = "result";
  }
  function newQuery() {
    const c =
      hub.owner(current.value.id) === hub.project
        ? current.value
        : connections.value.find((v) => hub.owner(v.id) === hub.project);
    if (!c) {
      message.info("请先为当前项目添加数据库连接");
      return;
    }
    if (!catalogs[c.id]) void connect(c, true);
    else create(c.id);
  }
  function run(selection?: string) {
    if (tab.value?.view === "query") return load(tab.value, selection);
  }
  function activateTab(key: string) {
    const next = tabs.value.find((t) => t.key === key);
    if (next) hub.database(next.id);
    active.value = key;
    if (tab.value?.stale) void refresh();
  }
  function refresh() {
    if (tab.value?.group) {
      message.info("请重新打开「脚本」核对语句和参数");
      return;
    }
    if (tab.value)
      return load(
        tab.value,
        tab.value.view === "query" ? tab.value.executed : undefined,
        true,
      );
  }
  function mongo(t: Tab) {
    return (
      connections.value.find((c) => c.id === t.id)?.profile.kind === "mongo"
    );
  }
  function paging(t: Tab) {
    return mongo(t) || (t.view === "data" && !!catalogs[t.id]?.paging);
  }
  function browseArgs(t: Tab, page = t.page || 1, size = t.size || 50) {
    return JSON.stringify({
      object: t.object,
      page,
      size,
      sorts: t.sorts || [],
      filters: t.fieldFilter || [],
      any: t.matchAny || false,
      count: t.count || false,
    });
  }
  function pickGroup(index: number) {
    const t = tab.value;
    if (!t?.group?.[index] || t.running) return;
    t.groupIndex = index;
    t.result = t.group[index];
    t.page = 1;
    t.sorts = [];
    t.filter = "";
  }
  function runGroup(sql: string[], args: unknown[]) {
    const t = tab.value;
    if (t?.view === "query" && t.id !== "demo")
      return load(t, sql.join(";\n"), false, { sql, args });
  }
  async function load(
    t: Tab,
    selection?: string,
    refreshing = false,
    script?: { sql: string[]; args: unknown[] },
  ) {
    if (prompt.value) return;
    const structure = t.view === "design";
    if (structure && dirtyTab(t)) return;
    t.schemaDraft = undefined;
    const documentText = t.text;
    const text = structure ? t.object : (selection || t.text).trim();
    if (!text || t.running) return;
    // Redis 查询只传 SCAN 模式。删除必须通过独立 IPC 并重新认证。
    const del = text.match(/^del[ \t]+([^\s;]+);?$/i);
    if (del && typeOf(current.value) === "redis") {
      requestDelete(del[1]);
      return;
    }
    const kind = typeOf(current.value);
    const inspected =
      kind === "mongo" ? "" : kind === "redis" ? text : codeOnly(text);
    if (
      !structure &&
      !paging(t) &&
      (/\b(del|drop|delete|truncate|flushdb|flushall|unlink|update|alter|insert|replace|merge|destroy|rename|remove|deleteOne|deleteMany|dropDatabase|dropCollection|updateOne|updateMany|findOneAndDelete|replaceOne|grant|revoke|shutdown|eval|evalsha)\b/i.test(
        inspected,
      ) ||
        (typeOf(current.value) === "redis" &&
          /^(set|setex|mset|expire|persist|hdel|hset|incr|lpop|rpop|srem|zrem|restore|move|swapdb)\s/i.test(
            text,
          )))
    ) {
      requestDelete();
      return;
    }
    const requestId = crypto.randomUUID(),
      start = performance.now();
    const ctrl = new AbortController();
    controllers.set(requestId, ctrl);
    t.stale = false;
    t.running = requestId;
    t.error = "";
    pane.value = "result";
    try {
      const grouped = script
        ? (
            await api<{ results: Result[] }>("execute", {
              id: t.id,
              action: "script",
              requestId,
              text: JSON.stringify(script),
            })
          ).results.map(displayResult)
        : undefined;
      const output = grouped
        ? grouped[0]
        : t.id === "demo"
          ? await runDemo(text, ctrl.signal)
          : await api<Result>("execute", {
              requestId,
              id: t.id,
              action: structure
                ? "describe"
                : mongo(t)
                  ? "mongo_page"
                  : paging(t)
                    ? "browse"
                    : "query",
              text: mongo(t)
                ? JSON.stringify({
                    text,
                    ...t.mongo,
                    size: t.size || 50,
                    skip: refreshing ? ((t.page || 1) - 1) * (t.size || 50) : 0,
                  })
                : paging(t)
                  ? browseArgs(t)
                  : text,
            });
      if (structure && (output.object !== t.object || !output.fields?.length))
        throw Error("未能读取当前表的结构");
      if (!refreshing) {
        t.page = 1;
        t.sorts = [];
        t.filter = "";
        t.total = undefined;
      }
      if (paging(t)) {
        if (output.total !== undefined) t.total = output.total;
        if (!output.more && (output.rows.length || (t.page || 1) === 1))
          t.total = ((t.page || 1) - 1) * (t.size || 50) + output.rows.length;
        if (
          output.more &&
          t.total !== undefined &&
          t.total <= (t.page || 1) * (t.size || 50)
        )
          t.total = undefined;
        t.count = false;
        t.loaded = {
          page: t.page,
          size: t.size,
          fieldFilter: t.fieldFilter,
          sorts: t.sorts,
          total: t.total,
          matchAny: t.matchAny,
        };
      }

      if (!refreshing || !t.executedDoc) t.executedDoc = documentText;
      t.outdated = false;
      t.executedAt = new Date().toLocaleTimeString("zh-CN", { hour12: false });
      t.executed = structure ? undefined : text;
      t.selection = undefined;
      t.group = grouped;
      t.groupIndex = 0;
      t.result = grouped ? output : displayResult(output);
    } catch (e) {
      if (t.result) {
        t.outdated = true;
        if (t.loaded) Object.assign(t, t.loaded);
      }
      t.count = false;
      t.error = String(e);
      if (/连接中断|请求超时|访问权限|认证失败/.test(t.error))
        status[t.id] = "连接待核实";
      if (tabs.value.includes(t) && t.error === "需要重新认证")
        login.value = connections.value.find((c) => c.id === t.id);
    } finally {
      t.ms = Math.max(1, Math.round(performance.now() - start));
      if (
        t.view === "query" &&
        tabs.value.includes(t) &&
        mask(text) === text &&
        !/password|passwd|token|secret|auth\s|密钥|密码/i.test(text)
      ) {
        history.value.unshift({
          id: t.id,
          time: new Date().toLocaleTimeString("zh-CN", { hour12: false }),
          text,
          ms: t.ms,
          ok: !t.error,
        });
        history.value.length = Math.min(50, history.value.length);
      }
      controllers.delete(requestId);
      t.running = undefined;
    }
  }
  function cancel(t = tab.value) {
    if (!t?.running) return;
    if (t.id === "demo") controllers.get(t.running)?.abort();
    else
      void api("cancel", { requestId: t.running }).catch((e) =>
        message.error(String(e)),
      );
  }
  function targets(key: string, scope: CloseScope) {
    const index = tabs.value.findIndex((t) => t.key === key);
    if (index < 0) return [];
    return tabs.value.filter(
      (_, i) =>
        scope === "all" ||
        (scope === "others"
          ? i !== index
          : scope === "left"
            ? i < index
            : scope === "right"
              ? i > index
              : i === index),
    );
  }
  function resolveClose(accepted: boolean) {
    const action = confirmAction;
    prompt.value = undefined;
    confirmAction = undefined;
    if (accepted) action?.();
  }
  function review(
    group: Tab[],
    action: () => void,
    disconnect?: string,
    remove = false,
  ) {
    if (prompt.value) return;
    const dirty = group.filter(dirtyTab).length;
    const running = group.filter((t) => t.running).length;
    if (!dirty && !running && !remove) {
      action();
      return;
    }
    prompt.value = { count: group.length, dirty, running, disconnect, remove };
    confirmAction = action;
  }
  function discard(group: Tab[], remember = true) {
    const selected = tab.value;
    const before = tabs.value;
    const removed = new Set(group.map((t) => t.key));
    const remaining = before.filter((t) => !removed.has(t.key));
    for (const t of group) cancel(t);
    if (remember) {
      // 只在内存保留文本，批量关闭时优先恢复用户正在查看的标签。
      const drafts = group.map((t) => ({
        view: t.view,
        object: t.object,
        previewObject: t.previewObject,
        id: t.id,
        name: t.name,
        text: t.text,
        initial: t.initial,
        index: before.indexOf(t),
      }));
      const focus = selected ? group.indexOf(selected) : -1;
      if (focus >= 0) drafts.unshift(...drafts.splice(focus, 1));
      closed.value = [...drafts, ...closed.value].slice(0, 20);
    }
    if (selected && removed.has(selected.key)) {
      lastId.value = remember ? selected.id : "demo";
      const index = before.indexOf(selected);
      activateTab(
        (remaining.find((t) => before.indexOf(t) > index) ?? remaining.at(-1))
          ?.key ?? "",
      );
      pane.value = "result";
    }
    tabs.value = remaining;
  }
  function close(key = active.value, scope: CloseScope = "current") {
    const group = targets(key, scope).filter(
      (t) => scope === "current" || !t.pinned,
    );
    if (group.length) review(group, () => discard(group));
  }
  function reopen() {
    if (prompt.value) return;
    const draft = closed.value.shift();
    if (!draft) return;
    const { index, ...content } = draft;
    const key = crypto.randomUUID();
    tabs.value.splice(Math.min(index, tabs.value.length), 0, {
      ...content,
      key,
      ms: 0,
    });
    activateTab(key);
    pane.value = "result";
  }
  async function connect(c: Connection, open = false) {
    if (c.id === "demo" || busy(c.id)) return;
    loading.value.push(c.id);
    try {
      catalogs[c.id] = await api<Catalog>("execute", {
        requestId: crypto.randomUUID(),
        id: c.id,
        action: "catalog",
        text: "",
      });
      status[c.id] = "上次连接成功 · " + new Date().toLocaleTimeString();
      if (open) create(c.id);
    } catch (e) {
      status[c.id] = String(e) === "需要重新认证" ? "需认证" : "连接失败";
      if (String(e) === "需要重新认证") login.value = c;
      else message.error(String(e));
    } finally {
      loading.value = loading.value.filter((k) => k !== c.id);
    }
  }
  function resetConnection(id: string, changed: boolean) {
    delete status[id];
    delete catalogs[id];
    if (changed) {
      history.value = history.value.filter((h) => h.id !== id);
      closed.value = closed.value.filter((t) => t.id !== id);
      invalidate(id);
    }
  }
  function disconnect(c: Connection, remove = false) {
    const group = tabs.value.filter((t) => t.id === c.id);
    review(
      group,
      () => void finishDisconnect(c, remove),
      c.profile.name,
      remove,
    );
  }
  async function finishDisconnect(c: Connection, remove: boolean) {
    try {
      await api("disconnect", { id: c.id, remove });
      delete catalogs[c.id];
      discard(
        tabs.value.filter((t) => t.id === c.id),
        false,
      );
      closed.value = closed.value.filter((t) => t.id !== c.id);
      if (lastId.value === c.id) lastId.value = "demo";
      history.value = history.value.filter((h) => h.id !== c.id);
      if (remove) await inventory();
    } catch (e) {
      message.error(String(e));
    }
  }
  async function preview(c: Connection, object: string, design = false) {
    if (mask(object) !== object) {
      message.warning("对象名称含敏感信息，已限制自动预览");
      return;
    }
    const type = typeOf(c);
    const tablePage = type === "mysql" || type === "postgres";
    if (design && objectKind(c.id, object) !== "table") {
      message.info("仅支持设计已识别的表");
      return;
    }
    if (tablePage) {
      const view = design ? "design" : "data";
      const existing = tabs.value.find(
        (t) => t.id === c.id && t.view === view && t.object === object,
      );
      if (existing) {
        hub.database(c.id);
        active.value = existing.key;
        if (!existing.result) await refresh();
        return;
      }
      // 设计页永远只发送对象名。数据页的只读预览语句不能在表标签里改写。
      if (design) {
        create(c.id, object, "", { view, object });
        await refresh();
        return;
      }
    }
    const quote = ["mysql", "gbase8a"].includes(type) ? "`" : '"';
    const identifier = object
      .split(".")
      .map((n) => quote + n.replaceAll(quote, quote + quote) + quote)
      .join(".");
    let sql = "SELECT * FROM " + identifier + " LIMIT 100;";
    if (type === "dm")
      sql = "SELECT * FROM " + identifier + " WHERE ROWNUM <= 100;";
    if (type === "gbase8s") sql = "SELECT FIRST 100 * FROM " + identifier + ";";
    if (type === "mongo") sql = object + "\n{}";
    if (type === "redis") sql = object.replace(/[?*\[\]\\]/g, "\\$&");
    if (tablePage) {
      create(c.id, object, sql, { view: "data", object });
      await refresh();
    } else {
      create(c.id, object, sql, {
        view: "query",
        previewObject:
          type === "mongo" || type === "redis" ? undefined : object,
      });
      await run();
    }
  }
  create("demo", examples[0].name, examples[0].sql);
  return {
    status,
    pickGroup,
    runGroup,
    rename,
    findTabs,
    pendingModal,
    paging,
    browseArgs,
    dirtyTab,
    canDesign,
    showComments,
    toggleComments,
    danger,
    requestDelete,
    invalidate,
    resetConnection,
    saved,
    connections,
    drivers,
    catalogs,
    objectKind,
    tabObject,
    loading,
    busy,
    login,
    tabs,
    active,
    activateTab,
    tab,
    current,
    history,
    dark,
    pane,
    theme,
    inventory,
    create,
    newQuery,
    run,
    refresh,
    cancel,
    close,
    targets,
    closed,
    reopen,
    prompt,
    resolveClose,
    connect,
    disconnect,
    preview,
  };
});
