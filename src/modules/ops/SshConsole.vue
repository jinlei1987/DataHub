<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  ScrollText,
  Settings2,
  Columns2,
  Rows2,
  Grid2X2,
  SquarePlus,
  Search,
  Minus,
  Plus,
  FolderOpen,
  ArrowLeftRight,
  Activity,
  TerminalSquare,
} from "lucide-vue-next";
import { mask } from "../../api/privacy";
import { names } from "../../api/client";
import { useOps, type Asset } from "../../stores/ops";
import SshFiles from "./SshFiles.vue";
import SshFileEditor, { type RemoteDocument } from "./ssh-file-editor.vue";
import TransferCenter from "./ssh-transfer-center.vue";
import { useTransfers, activeJob } from "../../stores/ssh-transfers";
import SshLogs from "./ssh-logs.vue";
import HostServices from "./host-services.vue";
import HostProcesses from "./host-processes.vue";
import SshMonitor from "./SshMonitor.vue";
import SshCommands from "./SshCommands.vue";
import TerminalPane from "./TerminalPane.vue";
const emit = defineEmits<{ started: [] }>();
const props = defineProps<{
    asset: Asset;
    tabKey: string;
    autoConnect: boolean;
    focusId?: string;
  }>(),
  hub = useOps();
const font = ref(
  Math.min(24, Math.max(10, Number(localStorage.getItem("ssh-font")) || 14)),
);
watch(font, (n) => localStorage.setItem("ssh-font", String(n)));
const savedTab = hub.opened.find((t) => t.key === props.tabKey);
const panes = ref(
    (savedTab?.paneHosts || [props.asset.id]).map((host, i) => ({
      number: i + 1,
      session: "",
      host,
      dir: savedTab?.dirs?.[i] || "",
    })),
  ),
  active = ref(
    panes.value.find((p) => p.host === savedTab?.focusId)?.number || 1,
  ),
  layout = ref<"columns" | "rows" | "grid">(savedTab?.layout || "columns"),
  tool = ref("");
const directories = ref<Record<number, string>>({});
const targets = new Map<number, InstanceType<typeof TerminalPane>>();
const hosts = computed(() =>
  hub.state.assets.filter(
    (a) => a.kind === "ssh" && a.project === props.asset.project,
  ),
);
const hostsById = computed(() => new Map(hosts.value.map((h) => [h.id, h])));
const current = computed(() =>
  panes.value.find((p) => p.number === active.value)!,
);
const focused = computed(() => hostsById.value.get(current.value.host));
const visible = computed(() => hub.page === props.tabKey);
const session = computed(() => current.value.session);
const queue = useTransfers();
const logs = ref<InstanceType<typeof SshLogs>>();
const files = ref<InstanceType<typeof SshFiles>>();
const document = ref<RemoteDocument>();
const openedFiles = ref("");
const pending = computed(
  () =>
    queue.jobs.filter((j) => j.host === focused.value?.id && activeJob(j))
      .length,
);
watch([tool, session], ([key, id]) => {
  if (key === "files") openedFiles.value = id;
});
watch(session, (value) => {
  if (!value) tool.value = "";
});
watch(
  () => [active.value, ...panes.value.map((p) => p.host)],
  () => {
    hub.syncPanes(
      props.tabKey,
      panes.value.map((p) => p.host),
      current.value.host,
    );
  },
);
// 从树中选中已打开的主机时，切到所在窗格，避免把输入发给之前的主机。
watch(
  () => props.focusId,
  (id) => {
    if (!id || current.value.host === id) return;
    const target = panes.value.find((p) => p.host === id);
    if (target) active.value = target.number;
  },
);
const layouts = [
  ["columns", "左右分屏", Columns2],
  ["rows", "上下分屏", Rows2],
  ["grid", "四分屏", Grid2X2],
] as const;
watch(
  () => [layout.value, ...panes.value.map((p) => p.dir)],
  () => {
    if (savedTab) {
      savedTab.layout = layout.value;
      savedTab.dirs = panes.value.map((p) => p.dir);
    }
  },
);
let nextNumber = panes.value.length;
function divide(mode: typeof layout.value) {
  layout.value = mode;
  const count = mode === "grid" ? 4 : 2;
  const host = current.value.host;
  // 新窗格先选主机再连接，切换布局不终止已有会话。
  if (panes.value.length < count) {
    const first = nextNumber + 1;
    while (panes.value.length < count)
      panes.value.push({ number: ++nextNumber, session: "", host, dir: "" });
    active.value = first;
  }
}
function remove(n: number) {
  if (panes.value.length <= 1) return;
  panes.value = panes.value.filter((p) => p.number !== n);
  if (active.value === n) active.value = panes.value[0].number;
  if (panes.value.length === 2 && layout.value === "grid")
    layout.value = "columns";
}
const tools = [
  ["files", "文件管理", FolderOpen],
  ["transfers", "传输任务", ArrowLeftRight],
  ["logs", "实时日志", ScrollText],
  ["services", "服务与端口", Settings2],
  ["metrics", "主机监控", Activity],
  ["commands", "快捷命令", TerminalSquare],
] as const;
</script>
<template>
  <header class="op-line op-head ssh-head">
    <TerminalSquare /><b v-if="focused" :title="mask(hub.caption(focused))"
      >{{ names[focused.env] }} · {{ mask(hub.describe(focused)) }}</b
    >
    <span class="spacer" />
    <button title="搜索终端" @click="targets.get(active)?.find()">
      <Search />
    </button>
    <button title="减小字体" :disabled="font <= 10" @click="font--">
      <Minus />
    </button>
    <small>{{ font }}</small>
    <button title="增大字体" :disabled="font >= 24" @click="font++">
      <Plus />
    </button>
    <button
      v-for="[mode, title, icon] in layouts"
      :key="mode"
      :title="title"
      :aria-label="title"
      :aria-pressed="layout === mode && panes.length > 1"
      :class="{ chosen: layout === mode && panes.length > 1 }"
      :disabled="mode !== 'grid' && panes.length > 2"
      @click="divide(mode)"
    >
      <component :is="icon" />
    </button>
    <button
      title="新建终端 Tab"
      aria-label="新建终端 Tab"
      :disabled="!focused"
      @click="focused && hub.openTerminal(focused)"
    >
      <SquarePlus />Tab
    </button>
  </header>
  <div class="panes" :class="panes.length > 1 ? layout : ''">
    <template v-for="pane in panes" :key="pane.number + ':' + pane.host">
      <TerminalPane
        v-if="hostsById.has(pane.host)"
        :ref="
          (el) =>
            el
              ? targets.set(
                  pane.number,
                  el as InstanceType<typeof TerminalPane>,
                )
              : targets.delete(pane.number)
        "
        :asset="hostsById.get(pane.host)!"
        :hosts="hosts"
        :tab-key="tabKey"
        :auto-connect="
          autoConnect && pane.number === 1 && pane.host === asset.id
        "
        :visible="visible"
        :active="active === pane.number"
        :number="pane.number"
        :split="panes.length > 1"
        :font="font"
        @host="
          pane.host = $event;
          pane.dir = '';
        "
        @focus="active = pane.number"
        @remove="remove(pane.number)"
        @connected="
          pane.session = $event;
          delete directories[pane.number];
        "
        @cwd="directories[pane.number] = $event"
        @started="emit('started')"
      />
      <button v-else @click="remove(pane.number)">
        主机已不可用，关闭窗格
      </button>
    </template>
  </div>
  <div class="op-line op-head ssh-tools">
    <button
      v-for="[key, title, icon] in tools"
      :key="key"
      :disabled="!session"
      :title="session ? title : '请使用密码或指定私钥连接'"
      :class="{ chosen: tool === key }"
      @click="tool = tool === key ? '' : key"
    >
      <component :is="icon" />{{ title
      }}<span v-if="key === 'transfers' && pending" class="job-count">{{
        pending
      }}</span>
    </button>
    <span class="spacer" /><small>{{
      !focused?.ssh
        ? "系统 OpenSSH · 文件和监控请切换到密码或指定私钥"
        : "终端命令直接执行，无法撤销"
    }}</small>
  </div>
  <SshFileEditor
    v-if="document"
    :doc="document"
    :connected="panes.some((p) => p.session === document?.session)"
    @close="document = undefined"
    @saved="
      document = undefined;
      files?.refresh();
    "
  />
  <div v-if="session && focused" v-show="tool" class="ssh-tray" :key="session">
    <SshFiles
      v-if="openedFiles === session"
      v-show="tool === 'files'"
      ref="files"
      :session="session"
      :host="focused.id"
      :target="hub.describe(focused)"
      :cwd="directories[active] || current.dir || undefined"
      @visited="current.dir = $event"
      @directory="targets.get(active)?.changeDirectory($event)"
      @edit="document = $event"
      @follow="
        (path) => {
          tool = 'logs';
          logs?.add(path);
        }
      "
      @queued="tool = 'transfers'"
    />
    <SshLogs
      ref="logs"
      v-show="tool === 'logs'"
      :visible="visible && tool === 'logs'"
      :session="session"
    />
    <HostServices
      v-if="tool === 'services'"
      :session="session"
      :target="hub.describe(focused)"
    />
    <TransferCenter
      v-if="tool === 'transfers'"
      :session="session"
      :host="focused.id"
      :target="hub.describe(focused)"
    />
    <HostProcesses
      v-if="tool === 'processes'"
      :session="session"
      :target="hub.describe(focused)"
      @back="tool = 'metrics'"
    />
    <SshMonitor
      @manage="tool = 'processes'"
      v-else-if="tool === 'metrics'"
      :session="session"
      :visible="visible"
    />
    <SshCommands
      v-else-if="tool === 'commands'"
      :asset="focused"
      :session="session"
    />
  </div>
</template>
<style scoped>
.job-count {
  color: var(--accent);
  font-size: var(--small);
  font-variant-numeric: tabular-nums;
}
.ssh-tray {
  flex: 0 0 42%;
  min-height: 0;
  overflow: hidden;
}
.panes {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: minmax(0, 1fr);
  flex: 1;
  gap: var(--sm);
  background: var(--line);
  min-height: 0;
  min-width: 0;
}
.columns,
.grid {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.rows,
.grid {
  grid-template-rows: repeat(2, minmax(0, 1fr));
}
.grid > :last-child:nth-child(3) {
  grid-column: 1/-1;
}
.ssh-head button {
  padding-inline: var(--gap);
}
.ssh-head,
.ssh-tools {
  flex-wrap: nowrap;
  flex: none;
}
.ssh-tools {
  overflow-x: auto;
  white-space: nowrap;
  border-top: 1px solid var(--line);
  padding-block: var(--sm);
}
.ssh-tools small {
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
