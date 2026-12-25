<script setup lang="ts">
import {
  ref,
  reactive,
  computed,
  onMounted,
  onBeforeUnmount,
  watch,
} from "vue";
import {
  Modal,
  Modal as AModal,
  Input as AInput,
  Dropdown as ADropdown,
  Menu as AMenu,
  MenuItem as AMenuItem,
  message,
} from "ant-design-vue";
import {
  ArrowUp,
  Upload,
  Download,
  FolderOpen,
  FileText,
  RefreshCw,
  Pencil,
  FolderPlus,
  FilePlus2,
  MoreHorizontal,
  Search,
  LoaderCircle,
} from "lucide-vue-next";
import { useOps } from "../../stores/ops";
import { api } from "../../api/client";
import { mask, isSensitiveName } from "../../api/privacy";
import { useTransfers, sizeLabel } from "../../stores/ssh-transfers";
import type { RemoteDocument } from "./ssh-file-editor.vue";
const props = defineProps<{
  session: string;
  target: string;
  host: string;
  cwd?: string;
}>();
const emit = defineEmits<{
  visited: [path: string];
  follow: [path: string];
  directory: [path?: string];
  edit: [doc: RemoteDocument];
  queued: [];
}>();
type Row = {
  name: string;
  dir: boolean;
  size?: number;
  mode?: string;
  modified?: number;
};
type Listing = { path: string; root?: string; rootId?: string; rows: Row[] };
const panes = reactive<Listing[]>([
  { path: "", rows: [] },
  { path: "", rows: [] },
]);
const bookmarkKey = "ssh-directories:" + props.host;
const safePath = (s: unknown): s is string =>
  typeof s === "string" &&
  s.startsWith("/") &&
  !/[\x00-\x1f\x7f]/.test(s) &&
  s === mask(s) &&
  !isSensitiveName(s);
const saved = reactive<{ stars: string[]; recent: string[] }>({
  stars: [],
  recent: [],
});
try {
  const old = JSON.parse(localStorage.getItem(bookmarkKey) || "{}");
  saved.stars = old.stars?.filter(safePath) ?? [];
  saved.recent = old.recent?.filter(safePath) ?? [];
} catch {
  /* 本机存储不可用时保留本次记录 */
}
watch(saved, () => {
  try {
    localStorage.setItem(bookmarkKey, JSON.stringify(saved));
  } catch {
    message.warning("目录记录仅保留到关闭面板");
  }
});
function star() {
  const path = panes[1].path;
  if (!safePath(path)) return message.warning("该路径不适合本地保存");
  saved.stars = saved.stars.includes(path)
    ? saved.stars.filter((s) => s !== path)
    : [path, ...saved.stars];
}
const linked = ref(true);
let pendingPath = "";
function follow(path?: string) {
  if (!path || !linked.value || path === panes[1].path) return;
  if (busy.value || operation.value || permissions.value || batch.value)
    pendingPath = path;
  else load(1, path);
}
const sides = ["本机", "远端"],
  remote = ref(""),
  busy = ref(""),
  error = ref(""),
  mode = ref(""),
  permissions = ref<Row>();
const keywords = ref(["", ""]),
  marks = ref([new Set<string>(), new Set<string>()]);
const visible = computed(() =>
  panes.map((p, i) =>
    p.rows.filter((r) =>
      r.name.toLowerCase().includes(keywords.value[i].trim().toLowerCase()),
    ),
  ),
);
const selected = computed(() =>
  visible.value.map((rows, i) =>
    rows.filter((r) => marks.value[i].has(r.name)),
  ),
);
const queue = useTransfers();
const actions = {
  mkdir: "新建目录",
  new: "新建文件",
  rename: "重命名",
  move: "移动",
  copy: "复制",
  gzip: "压缩为 Gzip",
  gunzip: "解压 Gzip",
  extract: "解压到新目录",
};
type Operation = keyof typeof actions;
const operation = ref<{ action: Operation; source: string; value: string }>();
let mounted = true;
function call<T>(action: string, params: Record<string, unknown> = {}) {
  return api<T>("ssh_files", {
    session: props.session,
    request: { action, local: panes[0].path, remote: panes[1].path, ...params },
  });
}
async function task(title: string, work: () => Promise<void>) {
  if (busy.value || !mounted) return;
  busy.value = title;
  error.value = "";
  try {
    await work();
  } catch (e) {
    error.value = mask(String(e));
    message.error(error.value);
  } finally {
    busy.value = "";
  }
}
async function list(i: number, path = panes[i].path, choose = false) {
  const result = await call<Listing>(
    i ? "list" : choose ? "choose" : "local",
    i ? { remote: path } : { local: path },
  );
  if (!result || !mounted) return;
  result.rows.sort(
    (a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name),
  );
  marks.value[i].clear();
  if (panes[i].path !== result.path || choose) keywords.value[i] = "";
  panes[i] = result;
  if (i) {
    remote.value = result.path;
    if (mounted && safePath(result.path)) emit("visited", result.path);
    if (safePath(result.path))
      saved.recent = [
        result.path,
        ...saved.recent.filter((s) => s !== result.path),
      ].slice(0, 12);
  }
}
function load(i: number, path?: string, choose = false) {
  void task("正在读取目录", () => list(i, path, choose));
}
defineExpose({ refresh: () => load(1) });
function up(i: number) {
  load(i, panes[i].path.split("/").slice(0, -1).join("/") || (i ? "/" : ""));
}
function full(i: number, name: string) {
  return (
    (i
      ? panes[1].path
      : [panes[0].root, panes[0].path].filter(Boolean).join("/")
    ).replace(/\/$/, "") +
    "/" +
    name
  );
}
type Hit = { name: string; remote: string; dir?: boolean; line?: number };
const searching = ref(false),
  query = ref(""),
  searchMode = ref("name"),
  found = ref<Hit[]>([]),
  report = ref("");
function find() {
  void task("正在搜索", async () => {
    found.value = [];
    report.value = "";
    const r = await call<{ hits: Hit[]; limited: boolean; skipped: number }>(
      "search",
      { text: query.value, mode: searchMode.value },
    );
    found.value = r.hits;
    report.value =
      "找到 " +
      r.hits.length +
      " 项 · 跳过 " +
      r.skipped +
      " 项" +
      (r.limited ? " · 已达搜索上限" : "");
  });
}
function visit(hit: Hit) {
  searching.value = false;
  if (hit.dir) load(1, hit.remote.replace(/\/$/, "") + "/" + hit.name);
  else open(1, { dir: false, name: hit.name }, hit.remote, hit.line);
}
function open(i: number, row: Row, remotePath = panes[1].path, line?: number) {
  if (row.dir) {
    load(
      i,
      [panes[i].path.replace(/\/$/, ""), row.name]
        .filter((s) => s || i)
        .join("/"),
    );
    return;
  }
  if (!i) return;
  void task("正在读取文件", async () => {
    const r = await call<{ text: string; version: string }>("read", {
      remote: remotePath,
      name: row.name,
    });
    if (mounted)
      emit("edit", {
        ...r,
        name: row.name,
        session: props.session,
        target: props.target,
        remote: remotePath,
        line,
      });
  });
}
function toggle(i: number, rows: Row[], on: boolean) {
  for (const r of rows) {
    if (on) marks.value[i].add(r.name);
    else marks.value[i].delete(r.name);
  }
}
function transfer(i: number, rows: Row[]) {
  if (!rows.length || busy.value) return;
  const [local, server] = panes;
  if (!local.rootId || !server.path) {
    message.info("请先选择本机文件夹并打开远端目录");
    return;
  }
  if (rows.length > 256) {
    message.info("一次最多选择 256 项，请分批传输");
    return;
  }
  const action = i ? "下载" : "上传";
  const names =
    rows
      .slice(0, 5)
      .map((r) => r.name + (r.dir ? "/" : ""))
      .join("、") + (rows.length > 5 ? "…" : "");
  const requests = rows.map((r) => ({
    name: r.name,
    local: local.path,
    remote: server.path,
    rootId: local.rootId!,
  }));
  const dest = full(1 - i, "");
  Modal.confirm({
    title:
      action +
      (rows.length === 1
        ? rows[0].dir
          ? "文件夹"
          : "文件"
        : " " + rows.length + " 项"),
    content:
      mask(props.target + " · " + names + " → " + dest) +
      "。包含子目录及隐藏文件，同名目标不覆盖。",
    okText: action,
    onOk: () => {
      if (!mounted) return;
      for (const req of requests)
        queue.add(
          props.host,
          props.session,
          { ...req, action: i ? "download" : "upload" },
          dest + req.name,
        );
      marks.value[i].clear();
      emit("queued");
    },
  });
}
const bulkLabels = {
  batchMove: "批量移动",
  trash: "移入回收站",
  restore: "还原",
};
const batch = ref<{
  action: keyof typeof bulkLabels;
  remote: string;
  names: string[];
  destination: string;
  overwrite: boolean;
}>();
const bin = computed(() => panes[1].path.endsWith("/.opshub-trash"));
function prepare(action: keyof typeof bulkLabels, items = selected.value[1]) {
  if (
    !items.length ||
    items.length > 100 ||
    items.some((r) => r.name === ".opshub-trash")
  )
    return message.warning("请选择 1 至 100 项，不能包含回收站目录");
  batch.value = {
    action,
    remote: panes[1].path,
    names: items.map((r) => r.name),
    destination: "",
    overwrite: false,
  };
}
function perform() {
  const op = batch.value;
  if (!op) return;
  void task("正在" + bulkLabels[op.action], async () => {
    if (op.remote !== panes[1].path) throw Error("目录已变化");
    const result = await call<{ errors: { name: string; error: string }[] }>(
      op.action,
      op,
    );
    batch.value = undefined;
    await list(1);
    if (result.errors.length)
      Modal.warning({
        title: "未完成 " + result.errors.length + " 项",
        content: result.errors
          .map((r) => mask(r.name + " · " + r.error))
          .join("；"),
      });
    else
      message.success(
        bulkLabels[op.action] + "完成 · " + op.names.length + " 项",
      );
  });
}
function begin(action: Operation, row?: Row) {
  const source = row?.name ?? "";
  const value =
    action === "extract"
      ? source.replace(/\.(tar\.gz|tgz|zip|tar)$/i, "") + ".unpacked"
      : action === "move"
        ? panes[1].path
        : action === "copy"
          ? source + ".copy"
          : action === "gzip"
            ? source + ".gz"
            : action === "gunzip"
              ? source.replace(/\.gz$/i, "")
              : source;
  operation.value = { action, source, value };
}
function apply() {
  const op = operation.value;
  if (!op || !op.value) return;
  void task("正在" + actions[op.action], async () => {
    await call(op.action, {
      name: op.source || op.value,
      destination: op.value,
    });
    operation.value = undefined;
    message.success(actions[op.action] + "完成");
    await list(1);
  });
}
function chmod() {
  const row = permissions.value;
  if (!row || !/^[0-7]{3}$/.test(mode.value)) {
    message.error("请输入三位八进制权限");
    return;
  }
  void task("正在修改权限", async () => {
    await call("chmod", { name: row.name, mode: mode.value });
    permissions.value = undefined;
    await list(1);
  });
}
const hub = useOps();
const peers = computed(() =>
  hub.shells.flatMap((s) => {
    const a = hub.state.assets.find((v) => v.id === s.assetId);
    const current = hub.state.assets.find((v) => v.id === props.host);
    return current && a && a.project === current.project && a.id !== props.host
      ? [
          {
            id: s.session,
            label: mask(
              a.name +
                " · " +
                a.env +
                " · " +
                hub.describe(a) +
                " · 终端 " +
                s.number,
            ),
          },
        ]
      : [];
  }),
);
const sending = ref<string[]>([]),
  peer = ref(""),
  dest = ref(""),
  sourcePath = ref("");
function relay(rows: Row[]) {
  if (!peers.value.length)
    return message.info("请先连接同一项目下的另一台 SSH 服务器");
  peer.value = "";
  dest.value = "";
  sourcePath.value = panes[1].path;
  sending.value = rows.map((row) => row.name);
}
function send() {
  if (
    !sending.value.length ||
    !dest.value.startsWith("/") ||
    !peers.value.some((p) => p.id === peer.value)
  )
    return;
  void task("正在跨服务器传输", async () => {
    const res = await call<{ entries: number; bytes: number }>("relay", {
      remote: sourcePath.value,
      peer: peer.value,
      destination: dest.value,
      names: sending.value,
    });
    sending.value = [];
    message.success("已传输 " + res.entries + " 项 · " + sizeLabel(res.bytes));
  });
}
const drag = ref<{ from: number; rows: Row[] }>(),
  over = ref(-1);
function end() {
  drag.value = undefined;
  over.value = -1;
}
function drop(i: number) {
  const d = drag.value;
  end();
  if (d && d.from !== i) transfer(d.from, d.rows);
}
let timer: ReturnType<typeof setTimeout> | undefined;
const refresh = new Set<number>();
function sync() {
  if (!refresh.size || !mounted) return;
  if (busy.value) {
    timer = setTimeout(sync, 300);
    return;
  }
  const sides = [...refresh];
  refresh.clear();
  void task("正在刷新目录", async () => {
    for (const i of sides) await list(i);
  });
}
watch(
  () =>
    queue.jobs
      .filter((j) => j.session === props.session && j.phase === "done")
      .map((j) => j.id),
  (ids, old) => {
    for (const j of queue.jobs) {
      if (!ids.includes(j.id) || old.includes(j.id)) continue;
      if (j.request.action === "upload" && j.request.remote === panes[1].path)
        refresh.add(1);
      if (
        j.request.action === "download" &&
        j.request.rootId === panes[0].rootId &&
        j.request.local === panes[0].path
      )
        refresh.add(0);
    }
    clearTimeout(timer);
    timer = setTimeout(sync, 300);
  },
);
watch([() => props.cwd, linked], ([path]) => {
  pendingPath = "";
  follow(path);
});
watch([busy, operation, permissions, batch], () => {
  if (pendingPath) {
    const path = pendingPath;
    pendingPath = "";
    follow(path);
  }
});
onMounted(() => {
  load(1, props.cwd);
  window.addEventListener("pointerup", end);
  window.addEventListener("blur", end);
});
onBeforeUnmount(() => {
  mounted = false;
  clearTimeout(timer);
  window.removeEventListener("pointerup", end);
  window.removeEventListener("blur", end);
});
</script>
<template>
  <a-modal v-model:open="searching" title="搜索远端目录" :footer="null">
    <p>{{ mask(panes[1].path) }} · 内容搜索限 1 MiB 内文本，显示首次命中行</p>
    <div class="op-line">
      <select v-model="searchMode" class="op-text">
        <option value="name">文件名</option>
        <option value="content">文件内容</option>
      </select>
      <a-input
        v-model:value="query"
        placeholder="输入搜索词"
        @pressEnter="find"
      /><button :disabled="!!busy || !query.trim()" @click="find">搜索</button>
    </div>
    <p>{{ busy || report }}</p>
    <button
      class="op-line"
      v-for="h in found"
      :key="h.remote + '/' + h.name"
      @click="visit(h)"
    >
      {{ mask(h.remote + "/" + h.name) }}
      {{ h.line ? " · 第 " + h.line + " 行" : "" }}
    </button>
  </a-modal>
  <a-modal
    :open="!!sending.length"
    title="传到另一台服务器"
    :ok-button-props="{ disabled: !peer || !dest.startsWith('/') }"
    ok-text="核对传输目标"
    :confirm-loading="!!busy"
    @cancel="!busy && (sending = [])"
    @ok="send"
  >
    <p>
      {{ mask(target + " · " + sourcePath) }} · {{ mask(sending.join("、")) }}
    </p>
    <select class="op-text" aria-label="目标服务器" v-model="peer">
      <option value="">选择同项目在线服务器</option>
      <option v-for="p in peers" :key="p.id" :value="p.id">
        {{ p.label }}
      </option>
    </select>
    <a-input v-model:value="dest" placeholder="目标绝对目录，如 /tmp" />
    <p>经本机中转，不覆盖同名项。目录包含隐藏文件，传输期间请保持两端连接。</p>
  </a-modal>
  <div class="file-panel">
    <div
      v-for="(pane, i) in panes"
      :key="i"
      class="file-pane"
      :class="{ drop: drag && over === i && drag.from !== i }"
      @pointerenter="over = i"
      @pointerup="drop(i)"
    >
      <header class="op-line">
        <b>{{ sides[i] }}</b>
        <button
          v-if="!i && drag?.from === 1"
          class="op-grow"
          @pointerup.stop="
            relay(drag.rows);
            end();
          "
        >
          松开传到其他服务器
        </button>
        <button
          v-if="i"
          title="递归搜索"
          :disabled="!!busy || !pane.path"
          @click="
            searching = true;
            found = [];
            report = '';
          "
        >
          <Search />
        </button>
        <input
          v-if="i"
          v-model="remote"
          aria-label="远端路径"
          class="op-text op-grow"
          @keydown.enter="load(i, remote)"
        />
        <button
          v-else
          class="op-grow local"
          title="选择本机目录"
          :disabled="!!busy"
          @click="load(0, '', true)"
        >
          <FolderOpen /><span>{{
            pane.root
              ? mask([pane.root, pane.path].filter(Boolean).join("/"))
              : "选择文件夹"
          }}</span>
        </button>
        <button
          title="上级目录"
          :disabled="!pane.path || pane.path === '/' || !!busy"
          @click="up(i)"
        >
          <ArrowUp />
        </button>
        <button
          title="刷新目录"
          :disabled="!!busy || (!i && !pane.root)"
          @click="load(i)"
        >
          <RefreshCw />
        </button>
        <template v-if="i">
          <a-dropdown :trigger="['click']"
            ><button title="目录收藏与联动" :disabled="!!busy">
              <FolderOpen />
            </button>
            <template #overlay
              ><a-menu>
                <a-menu-item @click="star">{{
                  saved.stars.includes(pane.path) ? "取消收藏" : "收藏当前目录"
                }}</a-menu-item>
                <a-menu-item
                  @click="emit('directory', pane.path)"
                  :disabled="!pane.path"
                  >终端切到此目录</a-menu-item
                >
                <a-menu-item v-if="cwd" @click="linked = !linked">{{
                  linked ? "暂停跟随终端" : "跟随终端目录"
                }}</a-menu-item>
                <a-menu-item v-else @click="emit('directory')"
                  >启用目录联动</a-menu-item
                >
                <a-menu-item
                  v-for="s in saved.stars"
                  :key="'star' + s"
                  @click="load(1, s)"
                  >★ {{ s }}</a-menu-item
                >
                <a-menu-item
                  v-for="s in saved.recent"
                  :key="'recent' + s"
                  @click="load(1, s)"
                  >最近 · {{ s }}</a-menu-item
                >
                <a-menu-item
                  v-if="saved.recent.length"
                  @click="saved.recent = []"
                  >清空最近目录</a-menu-item
                >
              </a-menu></template
            ></a-dropdown
          >
          <button
            title="新建目录"
            :disabled="!!busy || !pane.path"
            @click="begin('mkdir')"
          >
            <FolderPlus />
          </button>
          <button
            title="新建文件"
            :disabled="!!busy || !pane.path"
            @click="begin('new')"
          >
            <FilePlus2 />
          </button>
        </template>
      </header>
      <div class="op-line filters">
        <input
          type="checkbox"
          :aria-label="'全选' + sides[i]"
          :checked="
            !!visible[i].length && selected[i].length === visible[i].length
          "
          :indeterminate="
            !!selected[i].length && selected[i].length !== visible[i].length
          "
          @change="
            toggle(i, visible[i], ($event.target as HTMLInputElement).checked)
          "
        />
        <Search /><input
          v-model="keywords[i]"
          type="search"
          class="op-grow"
          :aria-label="'筛选' + sides[i]"
          placeholder="筛选名称"
          @input="marks[i].clear()"
        />
        <template v-if="i && selected[i].length"
          ><button v-if="bin" :disabled="!!busy" @click="prepare('restore')">
            还原</button
          ><template v-else
            ><button :disabled="!!busy" @click="prepare('batchMove')">
              移动</button
            ><button :disabled="!!busy" @click="prepare('trash')">
              删除
            </button></template
          ></template
        >
        <small v-else>{{ visible[i].length }} 项</small>
        <button
          class="bulk"
          :disabled="!selected[i].length || !!busy"
          @click="transfer(i, selected[i])"
        >
          <component :is="i ? Download : Upload" />{{ i ? "下载" : "上传"
          }}{{ selected[i].length || "" }}
        </button>
      </div>
      <div class="rows">
        <div
          v-for="row in visible[i]"
          :key="row.name"
          class="op-line file-row"
          :class="{ marked: marks[i].has(row.name) }"
        >
          <input
            type="checkbox"
            :aria-label="'选择 ' + mask(row.name)"
            :checked="marks[i].has(row.name)"
            @change="toggle(i, [row], !marks[i].has(row.name))"
          />
          <button
            class="op-grow filename"
            :title="
              mask(row.name) +
              (row.modified
                ? ' · ' + new Date(row.modified * 1000).toLocaleString()
                : '')
            "
            @dblclick="open(i, row)"
            @keydown.enter.prevent="open(i, row)"
            @pointerdown.left="
              drag = {
                from: i,
                rows: marks[i].has(row.name) ? selected[i] : [row],
              }
            "
          >
            <component :is="row.dir ? FolderOpen : FileText" /><span>{{
              mask(row.name)
            }}</span>
          </button>
          <small v-if="!row.dir">{{ sizeLabel(row.size ?? 0) }}</small>
          <button
            v-if="i && row.mode"
            title="修改权限"
            :disabled="!!busy"
            @click="
              permissions = row;
              mode = row.mode;
            "
          >
            {{ row.mode }}
          </button>
          <button
            v-if="i && !row.dir"
            title="在线编辑"
            :disabled="!!busy"
            @click="open(i, row)"
          >
            <Pencil />
          </button>
          <button
            :disabled="!!busy"
            :title="i ? '下载' : '上传'"
            @click="transfer(i, [row])"
          >
            <component :is="i ? Download : Upload" />
          </button>
          <a-dropdown v-if="i" :trigger="['click']" :disabled="!!busy">
            <button title="更多文件操作"><MoreHorizontal /></button>
            <template #overlay
              ><a-menu
                @click="
                  ({ key }) =>
                    key === 'relay'
                      ? relay([row])
                      : key === 'trash' || key === 'restore'
                        ? prepare(key, [row])
                        : key === 'tail'
                          ? emit(
                              'follow',
                              (panes[1].path === '/' ? '' : panes[1].path) +
                                '/' +
                                row.name,
                            )
                          : begin(key as Operation, row)
                "
              >
                <a-menu-item v-if="!bin" key="relay"
                  >传到其他服务器</a-menu-item
                >
                <a-menu-item v-if="bin" key="restore">还原</a-menu-item>
                <a-menu-item
                  v-else-if="row.name !== '.opshub-trash'"
                  key="trash"
                  >移入回收站</a-menu-item
                >
                <a-menu-item
                  v-if="!row.dir && /\.(zip|tar|tgz|tar\.gz)$/i.test(row.name)"
                  key="extract"
                  >解压到新目录</a-menu-item
                >
                <a-menu-item v-if="!row.dir" key="tail">跟踪日志</a-menu-item
                ><a-menu-item key="rename">重命名</a-menu-item
                ><a-menu-item key="move">移动到目录</a-menu-item>
                <a-menu-item v-if="!row.dir" key="copy">复制副本</a-menu-item>
                <a-menu-item
                  v-if="!row.dir && !row.name.endsWith('.gz')"
                  key="gzip"
                  >压缩为 Gzip</a-menu-item
                >
                <a-menu-item
                  v-if="!row.dir && row.name.endsWith('.gz')"
                  key="gunzip"
                  >解压 Gzip</a-menu-item
                >
              </a-menu></template
            >
          </a-dropdown>
        </div>
        <p v-if="!visible[i].length">
          {{
            !i && !pane.root
              ? "选择本机目录后，可在两栏间拖拽文件或文件夹"
              : keywords[i]
                ? "没有匹配项"
                : busy || "当前目录为空"
          }}
        </p>
      </div>
    </div>
    <small v-if="busy || error" class="notice op-line" role="status"
      ><LoaderCircle v-if="busy" />{{ busy || error }}</small
    >
    <a-modal
      v-if="batch"
      open
      :title="bulkLabels[batch.action] + ' · ' + batch.names.length + ' 项'"
      ok-text="继续核对"
      cancel-text="取消"
      :confirm-loading="!!busy"
      :ok-button-props="{
        disabled:
          batch.action === 'batchMove' && !batch.destination.startsWith('/'),
      }"
      @ok="perform"
      @cancel="!busy && (batch = undefined)"
    >
      <b>{{ mask(target + " · " + batch.remote) }}</b>
      <p class="file-selection">{{ batch.names.map(mask).join("、") }}</p>
      <template v-if="batch.action === 'batchMove'"
        ><a-input
          v-model:value="batch.destination"
          placeholder="目标绝对目录"
        /><label
          ><input type="checkbox" v-model="batch.overwrite" />
          同名文件先移入目标回收站再替换</label
        ></template
      >
      <p v-else>
        {{
          batch.action === "trash"
            ? "移入当前目录的 .opshub-trash，可打开该目录还原。"
            : "恢复到原目录，重名时跳过。"
        }}
      </p></a-modal
    >
    <a-modal
      v-if="operation"
      open
      :title="actions[operation.action]"
      :ok-text="'确认' + actions[operation.action]"
      :ok-button-props="{ disabled: !operation.value }"
      :confirm-loading="!!busy"
      @ok="apply"
      @cancel="!busy && (operation = undefined)"
    >
      <p>{{ mask(target + " · " + full(1, operation.source)) }}</p>
      <a-input
        v-model:value="operation.value"
        aria-label="目标名称或目录"
        :placeholder="operation.action === 'move' ? '远端绝对目录' : '目标名称'"
      />
      <p>
        同名目标不会被覆盖。<template
          v-if="operation.action === 'gzip' || operation.action === 'gunzip'"
          >保留原文件，输入和解压后文件各限 32 MiB。</template
        >
      </p>
    </a-modal>
    <a-modal
      v-if="permissions"
      open
      title="修改远端权限"
      ok-text="确认修改"
      :confirm-loading="!!busy"
      @ok="chmod"
      @cancel="permissions = undefined"
    >
      <p>
        {{ mask(target + " · " + full(1, permissions.name)) }} · 原权限
        {{ permissions.mode }}
      </p>
      <a-input v-model:value="mode" aria-label="八进制权限" :maxlength="3" />
    </a-modal>
  </div>
</template>
<style scoped>
.file-selection {
  max-height: 30vh;
  overflow: auto;
  overflow-wrap: anywhere;
}
.file-pane {
  min-width: 0;
}
.file-pane header,
.filters {
  overflow-x: auto;
  flex-shrink: 0;
}
.file-panel {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  grid-template-rows: minmax(0, 1fr) auto;
  height: 100%;
}
.file-pane {
  display: flex;
  flex-direction: column;
  min-height: 0;
  border-right: 1px solid var(--line);
}
.file-pane header {
  padding: var(--gap);
  background: var(--wash);
}
.rows {
  overflow: auto;
  flex: 1;
}
.rows p {
  color: var(--secondary);
  text-align: center;
}
.file-row {
  border-bottom: 1px solid var(--grid);
  gap: var(--sm);
  padding-inline: var(--sm);
}
.file-row:hover,
.drop {
  background: var(--tint);
}
.file-row button {
  padding-inline: var(--sm);
}
.filename,
.local {
  justify-content: flex-start;
  min-width: 0;
}
.filename span,
.local span {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.filename svg,
.local svg {
  color: var(--accent);
  flex-shrink: 0;
}
.notice {
  grid-column: 1/-1;
  padding: var(--gap);
  overflow-wrap: anywhere;
}
.file-pane {
  min-width: 0;
}
.file-pane header {
  gap: var(--sm);
}
.file-pane header button {
  padding-inline: var(--sm);
}
.file-pane .op-text {
  width: 0;
}
.filters,
.file-row {
  padding-inline: var(--pad) var(--gap);
}
.filters {
  border-bottom: 1px solid var(--line);
  color: var(--secondary);
  padding-block: var(--sm);
  gap: var(--gap);
}
.filters input[type="search"] {
  background: transparent;
  border: 0;
  outline-color: var(--accent);
  color: var(--ink);
  font-size: var(--small);
}
.filters small,
.file-row small {
  white-space: nowrap;
}
input[type="checkbox"] {
  accent-color: var(--accent);
  margin: 0;
  cursor: pointer;
}
.bulk:not(:disabled) {
  color: var(--accent);
}
.file-row.marked {
  background: var(--tint);
}
.notice {
  border-top: 1px solid var(--line);
  padding: var(--sm) var(--gap);
}
@media (prefers-reduced-motion: no-preference) {
  .notice svg {
    animation: spin 1s linear infinite;
  }
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
