<script setup lang="ts">
import BastionFields from "./BastionFields.vue";
import ResourceFolder from "./ops/resource-folder.vue";
import ProjectPicker from "./ops/ProjectPicker.vue";
import { type Binding } from "../api/client";
import { mask } from "../api/privacy";
import { computed, ref, watch } from "vue";
import {
  Database,
  ChevronDown,
  ChevronRight,
  RefreshCw,
  Plus,
  Search,
  Unplug,
  Trash2,
  Bookmark,
  Layers3,
  FileJson2,
  Loader2,
  CopyPlus,
} from "lucide-vue-next";
import {
  Dropdown as ADropdown,
  Menu as AMenu,
  MenuItem as AMenuItem,
  Input as AInput,
  Modal as AModal,
  InputPassword as AInputPassword,
  InputNumber as AInputNumber,
  Select as ASelect,
  Checkbox as ACheckbox,
  Button as AButton,
  message,
} from "ant-design-vue";
import { OBJECT_TYPES, type ObjectKind } from "./object-types";
import { useWorkspace } from "../stores/workspace";
import {
  api,
  desktop,
  credentialStore,
  engines,
  names,
  titleOf,
  typeOf,
  emptyProfile,
  type Kind,
  type Connection,
} from "../api/client";
import DriverManager from "./DriverManager.vue";
import ContextMenu from "./ContextMenu.vue";
import { copyText } from "../api/clipboard";
defineProps<{ visible: boolean }>();
import { useOps, icons, labels, type Asset } from "../stores/ops";
import {
  FolderKanban,
  FolderPlus,
  Bot,
  MessagesSquare,
  PanelsTopLeft,
} from "lucide-vue-next";
const hub = useOps();
const resourceKinds = ["ssh", "docker"] as const;
const folderNames = { ssh: "服务器", docker: labels.docker };
const chats = computed(() =>
  hub.tabs.map((t) => t.asset).filter((a) => a.kind === "model"),
);
let previewKey: string | undefined;
function selectResource(asset: Asset, event: MouseEvent) {
  // 不用固定延时猜测系统双击速度，也不把复用中的标签当成刚创建的空白标签。
  if (event.detail <= 1) {
    const key = hub.open(asset);
    previewKey = event.detail === 1 ? key : undefined;
  }
}
function doubleClickResource(asset: Asset) {
  hub.openTerminal(asset, previewKey);
  previewKey = undefined;
}
const ws = useWorkspace();
watch(
  () => hub.project,
  () => {
    search.value = "";
    limits.value = {};
  },
);
const menu = ref<InstanceType<typeof ContextMenu>>();
const emit = defineEmits<{ transfer: [id: string, object: string] }>();
const details = ref<InstanceType<typeof ObjectDetails>>();
import ObjectDetails from "./ObjectDetails.vue";
const prefs = ref<
  Record<
    string,
    { favorite?: boolean; folder?: string; color?: string; last?: number }
  >
>(JSON.parse(localStorage.getItem("connection-layout") || "{}"));
const config = ref<Connection>(),
  folder = ref(""),
  color = ref("");
function savePref(id: string, patch: Record<string, unknown>) {
  prefs.value[id] = { ...prefs.value[id], ...patch };
  localStorage.setItem("connection-layout", JSON.stringify(prefs.value));
}
function relational(c: Connection) {
  return ["mysql", "postgres"].includes(typeOf(c));
}
function connectionMenu(e: MouseEvent, c: Connection) {
  const demo = c.id === "demo",
    busy = ws.busy(c.id),
    connected = !!ws.catalogs[c.id];
  menu.value?.show(e, [
    {
      label: "新建查询",
      disabled: busy,
      run: () => (connected ? ws.create(c.id) : ws.connect(c, true)),
    },
    {
      label: "刷新",
      disabled: busy,
      run: () => (demo ? message.success("本地对象已刷新") : ws.connect(c)),
    },
    {
      label: prefs.value[c.id]?.favorite ? "取消收藏" : "收藏连接",
      run: () => savePref(c.id, { favorite: !prefs.value[c.id]?.favorite }),
    },
    {
      label: "移至项目",
      disabled: demo,
      run: () => {
        hub.moving = c.id;
        hub.dialog = "move";
      },
    },
    {
      label: "分组与颜色",
      run: () => {
        folder.value = prefs.value[c.id]?.folder || "";
        color.value = prefs.value[c.id]?.color || "";
        config.value = c;
      },
    },
    {
      label: "新建表",
      disabled: !connected || !relational(c),
      run: () => details.value?.show(c, ""),
    },
    {
      label: "编辑连接",
      disabled:
        demo || busy || ws.tabs.some((t) => t.id === c.id && !!t.running),
      run: () => editConnection(c),
    },
    { label: "复制连接", disabled: demo, run: () => newConnection(c) },
    {
      label: "断开",
      disabled: busy || demo || !connected,
      run: () => ws.disconnect(c),
    },
  ]);
}
function objectMenu(e: MouseEvent, c: Connection, o: string) {
  const kind = ws.objectKind(c.id, o);
  menu.value?.show(e, [
    { label: "打开", run: () => ws.preview(c, o) },
    {
      label: "设计表",
      disabled: !relational(c) || kind !== "table",
      run: () => ws.preview(c, o, true),
    },
    ...(relational(c)
      ? [
          ...(kind === "table"
            ? [
                {
                  label: "新增索引或约束",
                  run: () => details.value?.show(c, o, "新增结构"),
                },
              ]
            : []),
          { label: "字段、索引与依赖", run: () => details.value?.show(c, o) },
          {
            label: kind === "view" ? "查看视图 DDL" : "查看建表 DDL",
            run: () => details.value?.show(c, o, "DDL"),
          },
          {
            label: "生成 SELECT",
            run: () => details.value?.show(c, o, "生成 SELECT"),
          },
          {
            label: "复制限定名",
            run: () => {
              const q =
                c.profile.kind === "mysql" ? String.fromCharCode(96) : '"';
              return copyText(
                (c.profile.kind === "mysql"
                  ? [c.profile.database, o]
                  : o.split(".")
                )
                  .map((n) => q + mask(n).replaceAll(q, q + q) + q)
                  .join("."),
              );
            },
          },
          {
            label: "数据传输",
            disabled: kind !== "table",
            run: () => emit("transfer", c.id, o),
          },
        ]
      : []),
    {
      label:
        typeOf(c) === "mongo"
          ? "复制集合名"
          : typeOf(c) === "redis"
            ? "复制键名"
            : kind === "view"
              ? "复制视图名"
              : kind === "table"
                ? "复制表名"
                : "复制对象名",
      run: () => copyText(mask(o)),
    },
  ]);
}
const search = ref(""),
  open = ref(false),
  pending = ref(false),
  pass = ref(""),
  remember = ref(true),
  rememberUnlock = ref(true),
  hint = ref(""),
  good = ref(false);
const form = ref(emptyProfile("mysql"));
// 搜索结果临时展开，不覆盖用户在各项目中的展开状态。
const collapsed = ref(new Map<string, Set<string>>());
const searchCollapsed = ref(new Set<string>());
const folds = computed(() => {
  if (search.value.trim()) return searchCollapsed.value;
  return collapsed.value.get(hub.project);
});
const expanded = (key: string) => !folds.value?.has(key);
function toggle(key: string) {
  const keys = folds.value;
  if (!keys) collapsed.value.set(hub.project, new Set([key]));
  else if (keys.has(key)) keys.delete(key);
  else keys.add(key);
}
const databaseGroup = (env: string) => "db-" + env;
const kinds = Object.keys(engines) as Kind[];
const groups = computed(() =>
  Object.entries(names)
    .map(([id, label]) => ({
      id,
      label,
      folders: resourceKinds
        .map((kind) => ({
          kind,
          key: kind + "-" + id,
          label: folderNames[kind],
          assets: hub.assets.filter(
            (a) =>
              a.env === id &&
              a.kind === kind &&
              (matches(folderNames[kind]) ||
                matches(labels[kind]) ||
                matches(a.name) ||
                matches(hub.describe(a))),
          ),
        }))
        .filter((folder) => folder.assets.length || !search.value.trim()),
      items: ws.connections
        .filter(
          (c) =>
            hub.owner(c.id) === hub.project &&
            c.profile.env === id &&
            (matchesConnection(c) ||
              matches(prefs.value[c.id]?.folder || "") ||
              branches.value.get(c.id)?.some((branch) => branch.items.length)),
        )
        .sort(
          (a, b) =>
            Number(!!prefs.value[b.id]?.favorite) -
              Number(!!prefs.value[a.id]?.favorite) ||
            (prefs.value[a.id]?.folder || "").localeCompare(
              prefs.value[b.id]?.folder || "",
            ) ||
            (prefs.value[b.id]?.last || 0) - (prefs.value[a.id]?.last || 0),
        ),
    }))
    .map((g) => ({
      ...g,
      count: g.folders.reduce(
        (total, folder) => total + folder.assets.length,
        g.items.length,
      ),
    }))
    .filter((g) => g.count),
);
const hasServerField = computed(() =>
  ["mongo", "gbase8s"].includes(form.value.kind),
);
const editing = ref<Connection>(),
  copying = ref(false),
  driverReady = ref(false);
const jdbc = computed(() => !["redis", "mongo"].includes(form.value.kind));
const available = computed(
  () =>
    desktop &&
    (jdbc.value ? driverReady.value : ws.drivers.includes(form.value.kind)),
);
const identity = computed(() => {
  const f = form.value;
  return [
    f.kind,
    f.host,
    f.port,
    f.username,
    f.database,
    f.server,
    f.tls,
    f.bastion?.targetId,
    f.driverId || "",
  ];
});
const changedTarget = computed(() => {
  const old = editing.value?.profile;
  return (
    old &&
    identity.value.some(
      (v, i) =>
        v !==
        [
          old.kind,
          old.host,
          old.port,
          old.username,
          old.database,
          old.server,
          old.tls,
          old.bastion?.targetId,
          old.driverId || "",
        ][i],
    )
  );
});
watch(identity, (after, before) => {
  if (after.some((v, i) => v !== before[i])) {
    hint.value = "";
    if (editing.value || after.at(-1) !== before.at(-1)) pass.value = "";
  }
});
watch(pass, () => {
  if (open.value) hint.value = "";
});

const matches = (value: string) =>
  value.toLowerCase().includes(search.value.toLowerCase().trim());
const limits = ref<Record<string, number>>({});
watch(search, () => {
  limits.value = {};
  searchCollapsed.value.clear();
});
const matchesConnection = (c: Connection) =>
  matches(c.profile.name) ||
  matches(titleOf(c)) ||
  matches(c.profile.database ?? "");
const PAGE_SIZE = 200;
function branchesFor(c: Connection) {
  const catalog = ws.catalogs[c.id];
  if (!catalog) return [];
  const type = typeOf(c);
  const fixed =
    type === "mongo" ? "collection" : type === "redis" ? "key" : undefined;
  const kinds: ObjectKind[] = fixed ? [fixed] : ["table", "view", "other"];
  const buckets = new Map<ObjectKind, string[]>(
    kinds.map((kind) => [kind, []]),
  );
  const all = matchesConnection(c) || matches(prefs.value[c.id]?.folder || "");
  for (const name of catalog.objects) {
    if (all || matches(name))
      buckets.get(fixed ?? ws.objectKind(c.id, name))!.push(name);
  }
  return kinds
    .map((kind) => ({
      kind,
      key: c.id + "-" + kind,
      items: buckets.get(kind)!,
    }))
    .filter(
      (branch) => branch.items.length || (all && branch.kind !== "other"),
    );
}
const branches = computed(
  () =>
    new Map(
      ws.connections
        .filter((c) => hub.owner(c.id) === hub.project)
        .map((c) => [c.id, branchesFor(c)]),
    ),
);
const refreshing = ref(false);
async function refresh() {
  if (refreshing.value) return;
  const project = hub.project;
  refreshing.value = true;
  try {
    await ws.inventory();
    if (project !== hub.project) return;
    await Promise.all(
      ws.saved
        .filter((c) => hub.owner(c.id) === project && ws.catalogs[c.id])
        .map((c) => ws.connect(c)),
    );
  } finally {
    refreshing.value = false;
  }
}
const chosenProject = ref("");
const validProject = computed(
  () => !!editing.value || hub.hasProject(chosenProject.value),
);
function editConnection(c: Connection) {
  if (
    ws.tabs.some((t) => t.id === c.id && t.view === "design" && ws.dirtyTab(t))
  ) {
    message.warning("请先保存或撤销此连接的表结构修改");
    return;
  }
  editing.value = c;
  copying.value = false;
  driverReady.value = false;
  form.value = { ...c.profile };
  pass.value = "";
  remember.value = c.remembered;
  hint.value = "";
  open.value = true;
}
function newConnection(copy?: Connection, env?: string) {
  chosenProject.value = hub.defaultProject;
  editing.value = undefined;
  copying.value = !!copy;
  driverReady.value = false;
  form.value = copy
    ? { ...copy.profile, name: copy.profile.name + " 副本" }
    : emptyProfile("mysql");
  if (env) form.value.env = env;
  pass.value = "";
  remember.value = true;
  hint.value = "";
  open.value = true;
}
function choose(kind: Kind) {
  if (editing.value || kind === form.value.kind) return;
  copying.value = false;
  driverReady.value = false;
  form.value = { ...emptyProfile(kind), env: form.value.env };
  pass.value = "";
  hint.value = "";
}
function setBastion(b?: Binding) {
  const f = form.value;
  if (!!b !== !!f.bastion) {
    const defaults = emptyProfile(f.kind);
    f.host = b ? "127.0.0.1" : defaults.host;
    f.port = b ? 0 : defaults.port;
  }
  if (f.bastion?.targetId !== b?.targetId) pass.value = "";
  f.bastion = b;
  hint.value = "";
}
async function save(test = false) {
  if (hub.projectPrompt || (!test && !validProject.value)) return;
  if (form.value.bastion && !form.value.bastion.session) {
    good.value = false;
    hint.value = "请先选择堡垒机中已打开的服务";
    return;
  }
  if (pending.value || !available.value) return;
  if (changedTarget.value && !pass.value) {
    good.value = false;
    hint.value = "目标、账号、驱动或 TLS 已变化，请重新输入密码";
    return;
  }
  const current = editing.value;
  if (!form.value.name.trim())
    form.value.name =
      engines[form.value.kind][0] +
      " · " +
      (form.value.bastion?.asset || form.value.host);
  pending.value = true;
  hint.value = "";
  try {
    const args = {
      project: current ? hub.owner(current.id) : chosenProject.value,
      id: current?.id,
      profile: { ...form.value },
      password: pass.value,
      remember: remember.value,
    };
    if (test) {
      const r = await api<{ version: string }>("test_connection", args);
      good.value = true;
      hint.value = "连接成功 · " + r.version;
      return;
    }
    const id = current?.id ?? (await api<string>("save_connection", args));
    if (current) {
      await api("update_connection", args);
      ws.resetConnection(id, !!changedTarget.value);
    }
    await ws.inventory();
    if (!current) hub.project = hub.projectScope(args.project);
    open.value = false;
    pass.value = "";
    search.value = "";
    const c = ws.saved.find((v) => v.id === id);
    if (c) {
      const keys = collapsed.value.get(hub.project);
      keys?.delete(c.profile.env);
      keys?.delete(databaseGroup(c.profile.env));
      await ws.connect(c, !current);
    }
    if (current) message.success("连接已更新");
  } catch (e) {
    good.value = false;
    hint.value = String(e);
  } finally {
    pending.value = false;
  }
}
function remove(c: Connection) {
  ws.disconnect(c, true);
}
async function unlock() {
  const c = ws.login;
  if (!c || pending.value) return;
  pending.value = true;
  try {
    await api("unlock", {
      id: c.id,
      password: pass.value,
      remember: rememberUnlock.value,
    });
    await ws.inventory();
    ws.login = undefined;
    await ws.connect(c, true);
  } catch (e) {
    message.error(String(e));
  } finally {
    pending.value = false;
  }
}
function activate(c: Connection) {
  savePref(c.id, { last: Date.now() });
  if (!ws.catalogs[c.id]) {
    void ws.connect(c, true);
    return;
  }
  toggle(c.id);
}
watch(
  () => ws.login,
  () => {
    pass.value = "";
    rememberUnlock.value = true;
  },
);
watch(open, (v) => {
  if (!v) pass.value = "";
});
defineExpose({ newConnection });
</script>
<template>
  <aside
    v-show="visible"
    id="connection-sidebar"
    class="sidebar"
    :aria-label="hub.ai ? '模型导航' : '项目资源'"
  >
    <div class="side-heading">
      <strong>{{ hub.ai ? "AI 中心" : "项目空间" }}</strong><span
        class="spacer"
      /><button
        v-if="!hub.ai"
        title="刷新项目资源"
        :disabled="refreshing"
        @click="refresh"
      >
        <RefreshCw :class="{ spin: refreshing }" />
      </button>
      <a-dropdown v-if="!hub.ai" :trigger="['click']" placement="bottomRight">
        <button title="添加资源" aria-label="添加资源"><Plus /></button>
        <template #overlay>
          <a-menu>
            <a-menu-item key="database" @click="newConnection()"
              ><template #icon><Database /></template>数据库连接</a-menu-item
            >
            <a-menu-item
              v-for="k in resourceKinds"
              :key="k"
              @click="hub.edit(k)"
              ><template #icon><component :is="icons[k]" /></template
              >{{ labels[k] }}</a-menu-item
            >
            <a-menu-item key="project" @click="hub.requestProject()"
              ><template #icon><FolderPlus /></template>新建项目</a-menu-item
            >
          </a-menu>
        </template>
      </a-dropdown>
    </div>
    <template v-if="hub.ai">
      <button
        class="model-index"
        :class="{ chosen: hub.page === 'models' }"
        @click="hub.modelCenter()"
      >
        <PanelsTopLeft />模型服务<span class="spacer" />{{ hub.models.length }}
      </button>
      <div class="tree">
        <div class="session-label"><MessagesSquare />已打开的对话</div>
        <button
          v-for="a in chats"
          :key="a.id"
          class="chat-link"
          :class="{ chosen: a.id === hub.page }"
          @click="hub.open(a)"
          :title="mask(hub.caption(a))"
        >
          <Bot /><span
            >{{ mask(a.name)
            }}<small
              >{{ mask(hub.modelProjectName(a.project)) }} ·
              {{ names[a.env] }}</small
            ></span
          >
        </button>
        <div v-if="!chats.length" class="session-empty">暂无对话</div>
      </div>
    </template>
    <div v-show="!hub.ai" class="project-tree">
      <div class="project-switch">
        <FolderKanban />
        <select
          aria-label="当前项目"
          :title="mask(hub.title)"
          :value="hub.project"
          @change="hub.overview(($event.target as HTMLSelectElement).value)"
        >
          <option v-for="p in hub.projects" :key="p.id" :value="p.id">
            {{ mask(p.name) }}
          </option>
        </select>
        <button title="新建项目" @click="hub.requestProject()">
          <FolderPlus />
        </button>
      </div>
      <div class="search">
        <Search /><input
          placeholder="搜索连接或对象"
          aria-label="搜索连接或对象"
          v-model="search"
          type="search"
        />
      </div>
      <ContextMenu ref="menu" /><ObjectDetails ref="details" />
      <a-modal
        :open="!!config"
        title="连接分组与颜色"
        @cancel="config = undefined"
        @ok="
          savePref(config!.id, { folder, color });
          config = undefined;
        "
      >
        <a-input
          v-model:value="folder"
          placeholder="输入分组名"
          :maxlength="24" /><a-select
          style="width: 100%"
          v-model:value="color"
          :options="[
            { label: '默认', value: '' },
            { label: '蓝色', value: 'accent' },
            { label: '绿色', value: 'green' },
            { label: '橙色', value: 'amber' },
            { label: '红色', value: 'red' },
          ]"
      /></a-modal>
      <div class="tree">
        <div v-for="g in groups" :key="g.id">
          <button
            class="group env-group"
            :aria-expanded="expanded(g.id)"
            @click="toggle(g.id)"
          >
            <component :is="expanded(g.id) ? ChevronDown : ChevronRight" />{{
              g.label
            }}<span class="spacer" />{{ g.count }}
          </button>
          <template v-if="expanded(g.id)">
            <ResourceFolder
              v-if="g.items.length || !search.trim()"
              :environment="g.label"
              label="数据库"
              :count="g.items.length"
              :expanded="expanded(databaseGroup(g.id))"
              add-label="新建连接"
              @toggle="toggle(databaseGroup(g.id))"
              @add="newConnection(undefined, g.id)"
            >
              <div v-for="c in g.items" :key="c.id">
                <div
                  class="node"
                  @contextmenu.stop.prevent="connectionMenu($event, c)"
                >
                  <button
                    class="node-name"
                    :aria-expanded="
                      ws.catalogs[c.id] ? expanded(c.id) : undefined
                    "
                    @click="activate(c)"
                    :title="c.profile.name"
                  >
                    <component
                      class="arrow"
                      :is="
                        ws.catalogs[c.id] && expanded(c.id)
                          ? ChevronDown
                          : ChevronRight
                      "
                    />
                    <span class="db-icon"
                      ><Database :title="ws.status[c.id] || '尚未连接'" /><i
                        v-if="ws.catalogs[c.id]"
                        :title="ws.status[c.id]"
                        :class="{
                          lost:
                            ws.status[c.id] &&
                            !ws.status[c.id].startsWith('上次'),
                        }"
                    /></span>
                    <b
                      :style="{
                        color: prefs[c.id]?.color
                          ? 'var(--' + prefs[c.id]?.color + ')'
                          : undefined,
                      }"
                      >{{ prefs[c.id]?.favorite ? "★ " : ""
                      }}{{
                        prefs[c.id]?.folder ? prefs[c.id]?.folder + " / " : ""
                      }}{{ c.profile.name }}</b
                    ><small :title="ws.status[c.id] || '尚未连接'">{{
                      ws.status[c.id] && !ws.status[c.id].startsWith("上次")
                        ? ws.status[c.id]
                        : titleOf(c)
                    }}</small>
                  </button>
                  <Loader2 class="spin" v-if="ws.busy(c.id)" />
                  <div v-if="c.id !== 'demo'" class="node-tools">
                    <button title="复制连接" @click="newConnection(c)">
                      <CopyPlus />
                    </button>
                    <button
                      v-if="ws.catalogs[c.id]"
                      title="断开连接"
                      @click="ws.disconnect(c)"
                    >
                      <Unplug />
                    </button>
                    <button title="移除连接" @click="remove(c)">
                      <Trash2 />
                    </button>
                  </div>
                </div>
                <div v-if="ws.catalogs[c.id] && expanded(c.id)">
                  <template
                    v-for="branch in branches.get(c.id)"
                    :key="branch.key"
                  >
                    <button
                      :aria-expanded="expanded(branch.key)"
                      class="branch"
                      :data-object-kind="branch.kind"
                      @click="toggle(branch.key)"
                    >
                      <component
                        class="arrow"
                        :is="expanded(branch.key) ? ChevronDown : ChevronRight"
                      />
                      <component :is="OBJECT_TYPES[branch.kind].icon" />
                      {{ OBJECT_TYPES[branch.kind].label }}
                      <small>{{ branch.items.length }}</small>
                    </button>
                    <div
                      v-if="expanded(branch.key)"
                      class="objects"
                      :data-object-kind="branch.kind"
                    >
                      <button
                        v-for="o in branch.items.slice(
                          0,
                          limits[branch.key] || PAGE_SIZE,
                        )"
                        :key="o"
                        :title="'预览 ' + mask(o)"
                        :class="{
                          chosen:
                            ws.tab?.id === c.id &&
                            (o === (ws.tabObject(ws.tab) ?? ws.tab.name) ||
                              (c.id === 'demo' &&
                                ws.tab.name === '订单明细' &&
                                o === 'orders')),
                        }"
                        @contextmenu.stop.prevent="objectMenu($event, c, o)"
                        @click="ws.preview(c, o)"
                      >
                        <component
                          :is="OBJECT_TYPES[branch.kind].icon"
                        /><span>{{ mask(o) }}</span>
                      </button>
                      <button
                        v-if="
                          branch.items.length >
                          (limits[branch.key] || PAGE_SIZE)
                        "
                        @click="
                          limits[branch.key] =
                            (limits[branch.key] || PAGE_SIZE) + PAGE_SIZE
                        "
                      >
                        加载更多{{ OBJECT_TYPES[branch.kind].label }}…
                      </button>
                      <p v-if="!branch.items.length">
                        暂无可见{{ OBJECT_TYPES[branch.kind].label }}
                      </p>
                    </div>
                  </template>
                  <p v-if="ws.catalogs[c.id].truncated">
                    目录达上限，已列前 2 万项
                  </p>
                </div>
              </div>
            </ResourceFolder>
            <ResourceFolder
              v-for="directory in g.folders"
              :key="directory.key"
              :environment="g.label"
              :label="directory.label"
              :count="directory.assets.length"
              :expanded="expanded(directory.key)"
              :add-label="'添加' + labels[directory.kind]"
              @toggle="toggle(directory.key)"
              @add="hub.edit(directory.kind, undefined, g.id)"
            >
              <button
                v-for="a in directory.assets"
                :key="a.id"
                class="resource-node"
                :class="{ chosen: a.id === hub.selected?.id }"
                @click="selectResource(a, $event)"
                @dblclick="doubleClickResource(a)"
                :title="mask(hub.describe(a))"
                @contextmenu.prevent="
                  menu?.show($event, [
                    { label: '打开', run: () => hub.open(a) },
                    ...(a.kind === 'ssh'
                      ? [
                          {
                            label: '新建终端并连接',
                            run: () => hub.openTerminal(a),
                          },
                        ]
                      : []),
                    { label: '编辑资源', run: () => hub.edit(a.kind, a) },
                  ])
                "
              >
                <component :is="icons[a.kind]" /><b>{{ mask(a.name) }}</b>
                <small v-if="a.kind === 'docker'">{{
                  a.via ? "SSH" : "本机"
                }}</small>
              </button>
            </ResourceFolder>
          </template>
        </div>
        <p v-if="!groups.length">
          {{ search.trim() ? "没有匹配的对象" : "当前项目暂无资源" }}
        </p>
      </div>
    </div>
  </aside>
  <a-modal
    v-model:open="open"
    :title="editing ? '编辑连接 · ' + engines[form.kind][0] : '新建连接'"
    centered
    :keyboard="!pending && !hub.projectPrompt"
    width="620px"
    :footer="null"
    :mask-closable="false"
    :closable="!pending"
  >
    <ProjectPicker
      v-if="!editing && open"
      v-model="chosenProject"
      :disabled="pending"
      class="connection-project"
    />
    <div v-if="!editing" class="kinds">
      <button
        v-for="k in kinds"
        :key="k"
        :class="{ chosen: form.kind === k }"
        @click="choose(k)"
        :disabled="pending"
      >
        <component
          :is="k === 'redis' ? Layers3 : k === 'mongo' ? FileJson2 : Database"
        />{{ engines[k][0] }}
      </button>
    </div>
    <fieldset class="fields" :disabled="pending">
      <label
        >连接名称<a-input
          v-model:value="form.name"
          :placeholder="engines[form.kind][0] + ' · ' + form.host"
          :maxlength="60"
      /></label>
      <label
        >环境<a-select
          v-model:value="form.env"
          :disabled="pending"
          :options="
            Object.entries(names).map(([value, label]) => ({ label, value }))
          "
      /></label>
      <BastionFields
        v-if="open"
        :kind="form.kind"
        :disabled="pending"
        :model-value="form.bastion"
        @update:model-value="setBastion"
      />
      <label v-if="!form.bastion"
        >主机<a-input v-model:value="form.host" autocomplete="off"
      /></label>
      <label v-if="!form.bastion"
        >端口<a-input-number
          v-model:value="form.port"
          :min="1"
          :max="65535"
          :precision="0"
      /></label>
      <label :class="{ 'field-wide': !hasServerField && !jdbc }"
        >{{
          form.kind === "dm"
            ? "模式（可选）"
            : form.kind === "redis"
              ? "数据库编号"
              : "数据库"
        }}<a-input v-model:value="form.database"
      /></label>
      <label v-if="hasServerField"
        >{{ form.kind === "mongo" ? "认证库" : "实例名"
        }}<a-input
          v-model:value="form.server"
          :placeholder="form.kind === 'mongo' ? 'admin' : 'GBASEDBTSERVER'"
      /></label>
      <DriverManager
        :wide="hasServerField"
        v-if="open && jdbc"
        :key="form.kind"
        v-model="form.driverId"
        :kind="form.kind"
        :use-default="!editing && !copying"
        :disabled="pending"
        @ready="driverReady = $event"
      />
      <label
        >用户名<a-input v-model:value="form.username" autocomplete="off"
      /></label>
      <label
        >密码<a-input-password
          v-model:value="pass"
          :placeholder="
            editing
              ? changedTarget
                ? '请重新输入密码'
                : '留空复用当前凭据'
              : undefined
          "
          autocomplete="new-password"
          :visibility-toggle="false"
      /></label>
    </fieldset>
    <div class="security">
      <a-checkbox :disabled="pending" v-model:checked="remember"
        >长期记住密码（{{ credentialStore }}）</a-checkbox
      ><a-checkbox
        v-if="['mysql', 'postgres', 'mongo', 'redis'].includes(form.kind)"
        :disabled="pending"
        v-model:checked="form.tls"
        >强制 TLS 并验证证书</a-checkbox
      >
    </div>
    <div
      class="note"
      :class="{ failure: hint && !good, success: hint && good }"
    >
      {{
        !desktop
          ? "浏览器预览仅支持示例库，请使用桌面 App 连接。"
          : !available
            ? "请选择驱动版本，或点击「管理」导入 JDBC 驱动。"
            : hint ||
              (changedTarget
                ? "请核对新目标并重新输入密码，保存后会清空旧结果，保留查询文本。"
                : "环境仅用于分组和显示。保存前会先验证连接。")
      }}
    </div>
    <div class="actions">
      <a-button :disabled="!available || pending" @click="save(true)"
        >测试连接</a-button
      ><span class="spacer" /><a-button
        @click="open = false"
        :disabled="pending"
        >取消</a-button
      ><a-button
        type="primary"
        :disabled="!available || !validProject"
        :loading="pending"
        @click="save()"
        >{{ editing ? "保存修改" : "保存并连接" }}</a-button
      >
    </div>
  </a-modal>
  <a-modal
    :open="!!ws.login"
    title="重新连接"
    ok-text="连接"
    cancel-text="取消"
    :confirm-loading="pending"
    @cancel="ws.login = undefined"
    @ok="unlock"
  >
    <p>{{ ws.login?.profile.name }}</p>
    <div class="unlock-fields">
      <a-input-password
        v-model:value="pass"
        placeholder="连接密码"
        @press-enter="unlock"
        :visibility-toggle="false"
      />
      <a-checkbox :disabled="pending" v-model:checked="rememberUnlock">
        长期记住密码（{{ credentialStore }}）
      </a-checkbox>
    </div>
  </a-modal>
</template>
<style scoped>
.connection-project {
  margin-block: var(--pad);
}
.unlock-fields {
  display: grid;
  row-gap: var(--pad);
}
</style>
