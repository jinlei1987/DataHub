<script setup lang="ts">
import SqlTransaction from "./modules/sql-transaction.vue";
import DatabaseDiagnostics from "./modules/database-diagnostics.vue";
import { shortcut, windows } from "./api/client";
import { ref, computed, onMounted, onBeforeUnmount, watch } from "vue";
import {
  ArrowRightLeft,
  Trash2,
  PanelLeft,
  Plus,
  History,
  Sun,
  Moon,
  Database,
  Play,
  Square,
  ListFilter,
  FileCode2,
  Check,
  Clock3,
  ChevronDown,
  X,
  ShieldCheck,
  Table2,
  Keyboard,
  Undo2,
  FolderKanban,
  Sparkles,
  ArrowUpRight,
  CheckCircle2,
  CircleAlert,
  Maximize2,
  Minimize2,
} from "lucide-vue-next";
import {
  ConfigProvider as AConfigProvider,
  Drawer as ADrawer,
  theme,
  Modal as AModal,
  Select as ASelect,
} from "ant-design-vue";
import zhCN from "ant-design-vue/es/locale/zh_CN";
import { useWorkspaceSnapshot } from "./stores/workspace-snapshot";
import { useWorkspace } from "./stores/workspace";
import { message } from "ant-design-vue";
import { api, desktop, titleOf, typeOf, names } from "./api/client";
import DataTransfer from "./modules/DataTransfer.vue";
import { OBJECT_TYPES } from "./modules/object-types";
import WorkspaceTabs from "./modules/WorkspaceTabs.vue";
import Connections from "./modules/Connections.vue";
import RecycleBin from "./modules/RecycleBin.vue";
import QueryArchive from "./modules/QueryArchive.vue";
import ScriptRunner from "./modules/ScriptRunner.vue";
import Results from "./modules/Results.vue";
import TableDesigner from "./modules/TableDesigner.vue";
import SqlEditor, { releaseModels } from "./components/SqlEditor.vue";
import { version } from "../package.json";
import icon from "../src-tauri/icons/opshub.svg";
import { useOps } from "./stores/ops";
import { mask } from "./api/privacy";
import OpsPanel from "./modules/ops/OpsPanel.vue";
import ProjectAccess from "./modules/ops/ProjectAccess.vue";
import OpsForms from "./modules/ops/OpsForms.vue";
import "./styles/ops.css";
const hub = useOps();
const ws = useWorkspace(),
  editor = ref<InstanceType<typeof SqlEditor>>(),
  side = ref<InstanceType<typeof Connections>>();
watch(
  () => ws.tabs.map((t) => t.key),
  (keys) => releaseModels(keys),
  { flush: "post" },
);
const sidebar = ref(true),
  historyOpen = ref(false),
  keys = ref(false),
  maximize = ref(false),
  region = ref<HTMLElement>();
const designer = ref<InstanceType<typeof TableDesigner>>();
const transfer = ref<InstanceType<typeof DataTransfer>>();
const bin = ref<InstanceType<typeof RecycleBin>>();
const engine = computed(() => typeOf(ws.current));
const sql = computed(() => !["mongo", "redis"].includes(engine.value));
const width = ref(Number(localStorage.getItem("sidebar-width")) || 248),
  ratio = ref(Number(localStorage.getItem("editor-height")) || 39);
const shortcuts = [
  ["新建连接 / 在 AI 中心添加模型服务", shortcut("⌘ N")],
  ["新建查询", shortcut("⌘ T")],
  ["运行查询或选中内容", shortcut("⌘ Enter")],
  ["预览并保存表结构", shortcut("⌘ S")],
  ["格式化 SQL", shortcut("⇧ ⌘ F")],
  ["切换侧边栏", shortcut("⌘ B")],
  ["执行历史", shortcut("⇧ ⌘ H")],
  ["关闭当前标签", shortcut("⌘ W")],
  ["关闭全部标签", shortcut("⇧ ⌘ W")],
  ["重新打开关闭的标签", shortcut("⇧ ⌘ T")],
];
function drag(event: PointerEvent, orientation: string) {
  const target = event.currentTarget as HTMLElement,
    box = region.value?.getBoundingClientRect();
  const startWidth = width.value,
    startX = event.clientX;
  target.setPointerCapture(event.pointerId);
  target.onpointermove = (e) => {
    if (orientation === "vertical") {
      width.value = Math.max(
        202,
        Math.min(400, startWidth + e.clientX - startX),
      );
    } else if (box?.height) {
      ratio.value = Math.max(
        18,
        Math.min(72, ((e.clientY - box.top) * 100) / box.height),
      );
    }
  };
  target.onlostpointercapture = () => {
    target.onpointermove = null;
    localStorage.setItem("editor-height", String(ratio.value));
    localStorage.setItem("sidebar-width", String(width.value));
  };
}
function openQuery() {
  ws.newQuery();
}
const { remember: rememberWorkspace, start: startWorkspace } =
  useWorkspaceSnapshot();
const historyText = ref(""),
  historyStatus = ref("all");
const historyRows = computed(() =>
  ws.history.filter(
    (h) =>
      (historyStatus.value === "all" ||
        h.ok === (historyStatus.value === "ok")) &&
      [h.text, ws.connectionName(h.id), h.time]
        .join(" ")
        .toLowerCase()
        .includes(historyText.value.toLowerCase()),
  ),
);
const dirty = computed(
  () =>
    !!hub.live.length ||
    ws.tabs.some((t) => ws.dirtyTab(t) || t.manual || !!t.running) ||
    ws.pendingModal,
);
if (desktop)
  watch(dirty, (v) => {
    void api("workspace_dirty", { dirty: v }).catch(() => {});
  });
async function file(save: boolean) {
  const t = ws.tab;
  if (!t || t.view !== "query") return;
  const contents = t.text;
  try {
    const r = await api<string | null>("sql_file", {
      content: save ? contents : null,
    });
    if (r === null) return;
    if (save) {
      t.initial = contents;
      t.name = r;
      message.success("已保存 SQL 文件");
    } else ws.create(t.id, "SQL 文件", r);
  } catch (e) {
    message.error(String(e));
  }
}
const blocked = () =>
  !!document.querySelector(
    '.ant-modal-wrap:not([style*="display: none"]), .ant-drawer-open',
  );
function keydown(e: KeyboardEvent) {
  if (!(e.metaKey || e.ctrlKey) || blocked()) return;
  if (
    e.ctrlKey &&
    hub.selected?.kind === "ssh" &&
    (e.target as HTMLElement)?.closest(".xterm")
  )
    return;
  const key = e.key.toLowerCase();
  if (hub.ai && ["n", "t", "h"].includes(key)) {
    if (key !== "n") return;
    hub.edit("model");
  } else if (key === "n") side.value?.newConnection();
  else if (key === "t") e.shiftKey ? ws.reopen() : openQuery();
  else if (key === "w" && hub.page) {
    if (hub.selected) hub.close();
    else if (ws.tab) ws.activateTab(ws.active);
  } else if (key === "w") ws.close(ws.active, e.shiftKey ? "all" : "current");
  else if (key === "b") sidebar.value = !sidebar.value;
  else if (key === "h" && e.shiftKey) historyOpen.value = true;
  else if (hub.page) return;
  else if (key === "s" && ws.tab?.view === "design") designer.value?.save();
  else if (ws.tab?.view !== "query") return;
  else if (key === "s" && sql.value) void file(true);
  else if (key === "o" && sql.value) void file(false);
  else if (key === "f" && e.shiftKey && sql.value) editor.value?.formatQuery();
  else if (key === "enter" && e.shiftKey && sql.value)
    editor.value?.currentStatement();
  else if (key === "enter") ws.run(editor.value?.selection());
  else return;
  e.preventDefault();
  e.stopPropagation();
}
watch(
  () => ws.dark,
  (d) => (document.documentElement.dataset.mode = d ? "dark" : "light"),
  { immediate: true },
);
watch(
  () => hub.project,
  (p) => localStorage.setItem("ops-project", p),
);
const macWindow = desktop && !windows;
const fullscreen = ref(false);
let fullscreenTimer: number | undefined;
let fullscreenRevision = 0;
async function readFullscreen(revision: number, recheck = false) {
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    const active = await getCurrentWindow().isFullscreen();
    if (revision !== fullscreenRevision) return;
    fullscreen.value = active;
    // macOS 退出全屏时可能先发 resize，动画结束后才清除全屏标记。
    if (active && recheck) {
      fullscreenTimer = window.setTimeout(() => readFullscreen(revision), 800);
    }
  } catch {
    // 无法读取原生状态时给窗口按钮留出空间。
    if (revision === fullscreenRevision) fullscreen.value = false;
  }
}
function syncFullscreen() {
  window.clearTimeout(fullscreenTimer);
  const revision = ++fullscreenRevision;
  fullscreenTimer = window.setTimeout(() => readFullscreen(revision, true), 80);
}
let unlisten: (() => void) | undefined;
onMounted(async () => {
  if (macWindow) {
    void readFullscreen(++fullscreenRevision);
    window.addEventListener("resize", syncFullscreen);
    window.addEventListener("focus", syncFullscreen);
  }
  const previous = localStorage.getItem("ops-project");
  void ws.inventory().then(() => {
    if (
      previous &&
      hub.projects.some((p) => p.id === previous) &&
      !hub.page &&
      !hub.project
    )
      hub.overview(previous);
    void startWorkspace();
  });
  ws.run();
  window.addEventListener("keydown", keydown, true);
  if (desktop) {
    const { listen } = await import("@tauri-apps/api/event");
    unlisten = await listen<string>("tab-action", ({ payload }) => {
      if (blocked()) return;
      if (payload === "restore") ws.reopen();
      else if (hub.page) {
        if (hub.selected) hub.close();
        else if (ws.tab) ws.activateTab(ws.active);
      } else ws.close(ws.active, payload === "all" ? "all" : "current");
    }).catch(() => undefined);
  }
});
onBeforeUnmount(() => {
  fullscreenRevision++;
  window.clearTimeout(fullscreenTimer);
  window.removeEventListener("resize", syncFullscreen);
  window.removeEventListener("focus", syncFullscreen);
  unlisten?.();
  window.removeEventListener("keydown", keydown, true);
});
</script>
<template>
  <a-config-provider
    :locale="zhCN"
    :theme="{
      algorithm: ws.dark ? theme.darkAlgorithm : theme.defaultAlgorithm,
      token: { colorPrimary: ws.dark ? '#7796ff' : '#3e62e9', borderRadius: 8 },
    }"
  >
    <div
      class="shell"
      :class="{ native: macWindow, fullscreen }"
      :style="{ '--side': width + 'px', '--split': ratio + '%' }"
    >
      <header class="top" data-tauri-drag-region>
        <div
          class="title-side"
          :class="{ compact: !sidebar }"
          data-tauri-drag-region
        >
          <strong class="brand" data-tauri-drag-region
            ><img :src="icon" alt="" draggable="false" />OpsHub</strong
          >
          <button
            :title="shortcut('切换侧边栏 ⌘ B')"
            :aria-expanded="sidebar"
            aria-controls="connection-sidebar"
            @click="sidebar = !sidebar"
          >
            <PanelLeft />
          </button>
        </div>
        <WorkspaceTabs />
      </header>
      <div class="body">
        <nav class="space-rail" aria-label="主导航">
          <button
            title="项目空间"
            aria-label="项目空间"
            :aria-pressed="!hub.ai"
            @click="hub.overview()"
          >
            <FolderKanban />
          </button>
          <button
            title="AI 中心"
            aria-label="AI 中心"
            :aria-pressed="hub.ai"
            @click="hub.modelCenter()"
          >
            <Sparkles />
          </button>
          <div class="spacer" />
          <button title="快捷键" @click="keys = true"><Keyboard /></button>
          <button :title="ws.dark ? '浅色模式' : '深色模式'" @click="ws.theme">
            <component :is="ws.dark ? Sun : Moon" />
          </button>
        </nav>
        <Connections
          :visible="sidebar"
          ref="side"
          @transfer="(id, o) => transfer?.show(id, o)"
        />
        <div
          v-show="sidebar"
          class="divider y"
          @pointerdown="drag($event, 'vertical')"
        />
        <main>
          <div
            v-if="!hub.page"
            class="db-actions"
            role="toolbar"
            aria-label="数据库操作"
          >
            <button @click="openQuery"><FileCode2 />新建查询</button>
            <button @click="transfer?.show()">
              <ArrowRightLeft />数据传输
            </button>
            <DatabaseDiagnostics
              v-if="desktop && ['mysql', 'postgres'].includes(engine)"
              :statement="() => editor?.statement() || ''"
            />
            <span class="spacer" /><button @click="bin?.show()">
              <Trash2 />回收站
            </button>
            <button @click="historyOpen = true"><History />历史记录</button>
            <span class="rule" /><button
              class="primary"
              title="新建连接"
              @click="side?.newConnection()"
            >
              <Plus />新建连接
            </button>
          </div>

          <OpsPanel @database="side?.newConnection()" />
          <div v-show="!hub.page" class="db-space">
            <section v-if="!ws.tab" class="workspace-empty">
              <FileCode2 />
              <h3>暂无打开的查询</h3>
              <p class="muted">
                从左侧选择对象，或在「{{
                  ws.current.profile.name
                }}」中新建查询。
              </p>
              <div class="actions">
                <button class="primary" @click="ws.create(ws.current.id)">
                  <Plus />新建查询
                </button>
                <button v-if="ws.closed.length" @click="ws.reopen()">
                  <Undo2 />重新打开「{{ ws.closed[0].name }}」
                </button>
              </div>
            </section>

            <TableDesigner
              ref="designer"
              v-if="ws.tab?.view === 'design'"
              :key="ws.active"
            />
            <Results v-else-if="ws.tab?.view === 'data'" :key="ws.active" />
            <template v-else-if="ws.tab">
              <section class="toolbar">
                <button
                  class="play"
                  @click="ws.run(editor?.selection())"
                  :disabled="!!ws.tab.running"
                >
                  <Play fill="currentColor" />运行<kbd>{{
                    shortcut("⌘ ↵")
                  }}</kbd>
                </button>
                <button
                  title="停止查询"
                  @click="ws.cancel()"
                  :disabled="!ws.tab.running || ws.tab.submitting"
                >
                  <Square fill="currentColor" />
                </button>
                <span class="rule" />
                <button
                  v-if="sql"
                  title="格式化 SQL"
                  @click="editor?.formatQuery()"
                >
                  <ListFilter />格式化
                </button>
                <button
                  v-if="sql && desktop"
                  :title="shortcut('打开 SQL 文件 ⌘ O')"
                  @click="file(false)"
                >
                  打开
                </button>
                <button
                  v-if="sql && desktop"
                  :title="shortcut('保存 SQL 文件 ⌘ S')"
                  @click="file(true)"
                >
                  保存
                </button>
                <button
                  v-if="sql"
                  :title="shortcut('运行当前语句 ⇧ ⌘ ↵')"
                  @click="editor?.currentStatement()"
                >
                  当前语句</button
                ><ScriptRunner
                  v-if="ws.catalogs[ws.tab.id]?.paging && !ws.tab.manual"
                  :key="ws.active"
                /><span class="spacer" />
                <span class="muted" v-if="!sql">{{
                  engine === "redis"
                    ? "SCAN 模式或 DEL 键名"
                    : "首行集合名，后续为 JSON 条件"
                }}</span>
                <Database class="database" />
                <a-select
                  class="picker"
                  :value="ws.tab.id"
                  :bordered="false"
                  :dropdown-match-select-width="false"
                  title="在目标连接新建副本，不自动执行"
                  @change="(id) => ws.switchQuery(String(id), ws.tab?.text)"
                  :options="
                    ws.queryTargets.map((c) => ({
                      value: c.id,
                      label:
                        c.profile.name +
                        ' / ' +
                        ([
                          c.profile.database,
                          c.profile.schema || ws.catalogs[c.id]?.schema,
                        ]
                          .filter(Boolean)
                          .join(' / ') || titleOf(c)) +
                        (c.id === 'demo'
                          ? ''
                          : ' · ' +
                            c.profile.username +
                            ' · ' +
                            names[c.profile.env]),
                    }))
                  "
                />
                <SqlTransaction v-if="ws.supportedSql" />
                <span v-else class="read"
                  ><ShieldCheck />{{
                    engine === "redis"
                      ? "删除保护"
                      : ws.canDesign &&
                          ws.tab?.result?.versions &&
                          ws.tab.result.fields?.some((f) => f.editable)
                        ? "可编辑"
                        : "只读预览"
                  }}</span
                ><span class="rule" />
                <button title="切换编辑器最大化" @click="maximize = !maximize">
                  <component :is="maximize ? Minimize2 : Maximize2" />
                </button>
              </section>
              <section ref="region" class="region" :class="{ maximize }">
                <SqlEditor ref="editor" />
                <div
                  v-show="!maximize"
                  class="divider x"
                  @pointerdown="drag($event, 'horizontal')"
                >
                  <i />
                </div>
                <Results v-show="!maximize" />
              </section>
            </template>
          </div>
        </main>
      </div>
      <footer class="status">
        <template v-if="hub.page"
          ><b>{{
            hub.ai
              ? hub.selected
                ? mask(hub.modelProjectName(hub.selected.project))
                : "AI 中心"
              : mask(hub.title)
          }}</b>
          <span v-if="hub.selected"
            >{{ names[hub.selected.env] }} ·
            {{ mask(hub.describe(hub.selected)) }}</span
          >
          <div class="spacer" />
          <span>SSH 会话 {{ hub.live.length }}</span></template
        >
        <template v-else>
          <i /><b>{{ ws.current.profile.name }}</b
          ><span
            >{{ titleOf(ws.current) }} ·
            {{
              ws.current.id === "demo"
                ? "本地内存"
                : names[ws.current.profile.env]
            }}</span
          >
          <div class="spacer" />
          <template v-if="ws.tab && ws.tab.view !== 'query'">
            <span>{{
              [ws.current.profile.database, ws.current.profile.schema]
                .filter(Boolean)
                .join(" / ")
            }}</span>
            <span class="rule" />
            <span>{{
              ws.tab.view === "design"
                ? "表结构"
                : OBJECT_TYPES[ws.objectKind(ws.tab.id, ws.tab.object ?? "")]
                    .title
            }}</span>
            <span v-if="ws.tab.running">正在加载</span>
            <span v-else-if="ws.tab.error" class="failure">加载失败</span>
            <span v-else-if="ws.tab.result"><Clock3 />{{ ws.tab.ms }} ms</span>
          </template>
          <template v-else-if="ws.tab">
            <span v-if="ws.tab.running">正在查询</span>
            <span
              v-else-if="
                ws.tab.result &&
                (ws.tab.outdated || ws.tab.text !== ws.tab.executedDoc)
              "
              class="failure"
              >{{
                ws.tab.error
                  ? "查询失败 · 上次结果"
                  : ws.tab.outdated
                    ? "结果可能已过期"
                    : "SQL 已改动 · 上次结果"
              }}
              {{ ws.tab.executedAt }}</span
            ><span
              v-else-if="ws.tab.ms"
              :class="ws.tab.error ? 'failure' : 'success'"
              ><component :is="ws.tab.error ? CircleAlert : CheckCircle2" />{{
                ws.tab.error
                  ? "查询失败"
                  : ws.tab.outdated || ws.tab.executedDoc !== ws.tab.text
                    ? "上次结果"
                    : "执行成功"
              }}</span
            >
            <span v-if="ws.tab.ms"><Clock3 />{{ ws.tab.ms }} ms</span>
            <span class="rule" />行 {{ editor?.cursor.lineNumber || 1 }}，列
            {{ editor?.cursor.column || 1 }} <span>UTF-8</span
            ><span>{{
              sql ? "SQL" : engine === "redis" ? "SCAN" : "JSON"
            }}</span>
          </template>
        </template>
        <span class="rule" /><span title="OpsHub 版本">v{{ version }}</span>
      </footer>
    </div>
    <ProjectAccess />
    <OpsForms />
    <a-drawer
      title="执行历史"
      :open="historyOpen"
      @close="historyOpen = false"
      width="420"
      ><p class="muted">仅保留当前会话最近 50 条，点击可在新标签页打开。</p>
      <label v-if="desktop"
        ><input v-model="rememberWorkspace" type="checkbox" />
        本机加密保存查询草稿和 SSH 布局，重启恢复</label
      >
      <QueryArchive v-if="desktop" @close="historyOpen = false" />
      <div class="history-tools">
        <input
          type="search"
          v-model="historyText"
          placeholder="查找 SQL、连接或时间"
        /><select v-model="historyStatus">
          <option value="all">全部</option>
          <option value="ok">成功</option>
          <option value="error">失败</option>
        </select>
      </div>
      <p v-if="!historyRows.length">暂无历史记录</p>
      <button
        v-for="(h, i) in historyRows"
        :key="i"
        class="history"
        @click="
          ws.create(h.id, undefined, h.text);
          historyOpen = false;
        "
      >
        <span :class="h.ok ? 'success' : 'failure'"
          >{{ ws.connectionName(h.id) }} · {{ h.time }} · {{ h.ms }} ms
          <ArrowUpRight
        /></span>
        <code>{{ h.text }}</code>
      </button>
    </a-drawer>
    <a-modal v-model:open="keys" title="键盘快捷键" :footer="null"
      ><div class="shortcut" v-for="s in shortcuts" :key="s[0]">
        {{ s[0] }}<kbd>{{ s[1] }}</kbd>
      </div></a-modal
    >
    <DataTransfer ref="transfer" />
    <RecycleBin ref="bin" />
  </a-config-provider>
</template>
