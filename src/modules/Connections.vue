<script setup lang="ts">
import { shortcut } from "../api/client";
import icon from "../../src-tauri/icons/datahub.svg";
import { mask } from "../api/privacy";
import { computed, ref, watch } from "vue";
import {
  Database,
  Table2,
  ChevronDown,
  ChevronRight,
  RefreshCw,
  Plus,
  Search,
  Unplug,
  Trash2,
  FolderOpen,
  Bookmark,
  FileCode2,
  Layers3,
  KeyRound,
  FileJson2,
  Loader2,
  CopyPlus,
  Eye,
} from "lucide-vue-next";
import {
  Input as AInput,
  Modal as AModal,
  InputPassword as AInputPassword,
  InputNumber as AInputNumber,
  Select as ASelect,
  Checkbox as ACheckbox,
  Button as AButton,
  message,
} from "ant-design-vue";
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
import { examples } from "../api/demo";
import DriverManager from "./DriverManager.vue";
import ContextMenu from "./ContextMenu.vue";
import { copyText } from "../api/clipboard";
defineProps<{ visible: boolean }>();
const ws = useWorkspace();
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
function view(c: Connection, o: string) {
  return (
    !!ws.catalogs[c.id]?.views?.includes(o) ||
    (c.id === "demo" && ["order_items", "shipments"].includes(o))
  );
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
      label: "分组与颜色",
      run: () => {
        folder.value = prefs.value[c.id]?.folder || "";
        color.value = prefs.value[c.id]?.color || "";
        config.value = c;
      },
    },
    {
      label: "新建表 · SQL 预览",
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
  menu.value?.show(e, [
    { label: "打开", run: () => ws.preview(c, o) },
    {
      label: "设计表",
      disabled: !relational(c) || view(c, o),
      run: () => ws.preview(c, o, true),
    },
    ...(relational(c)
      ? [
          { label: "字段、索引与依赖", run: () => details.value?.show(c, o) },
          {
            label: "查看建表 DDL",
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
            disabled: view(c, o),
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
            : "复制表名",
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
const collapsed = ref<string[]>([]),
  form = ref(emptyProfile("mysql"));
const kinds = Object.keys(engines) as Kind[];
const groups = computed(() =>
  Object.entries(names)
    .map(([id, label]) => ({
      id,
      label,
      items: ws.connections
        .filter(
          (c) =>
            c.profile.env === id &&
            (matches(c.profile.name) ||
              matches(prefs.value[c.id]?.folder || "") ||
              objects(c).length),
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
    .filter((g) => g.items.length),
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
watch(search, () => (limits.value = {}));
const objects = (c: Connection) =>
  (ws.catalogs[c.id]?.objects ?? []).filter(
    (name) => matches(c.profile.name) || matches(name),
  );
const expanded = (key: string) =>
  !!search.value || !collapsed.value.includes(key);
function toggle(key: string) {
  collapsed.value = expanded(key)
    ? [...collapsed.value, key]
    : collapsed.value.filter((k) => k !== key);
}
async function refresh() {
  await ws.inventory();
  for (const c of ws.saved) if (ws.catalogs[c.id]) void ws.connect(c);
  if (!ws.saved.length) message.success("本地对象已刷新");
}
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
function newConnection(copy?: Connection) {
  editing.value = undefined;
  copying.value = !!copy;
  driverReady.value = false;
  form.value = copy
    ? { ...copy.profile, name: copy.profile.name + " 副本" }
    : emptyProfile("mysql");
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
async function save(test = false) {
  if (pending.value || !available.value) return;
  if (changedTarget.value && !pass.value) {
    good.value = false;
    hint.value = "目标、账号、驱动或 TLS 已变化，请重新输入密码";
    return;
  }
  const current = editing.value;
  if (!form.value.name.trim())
    form.value.name = engines[form.value.kind][0] + " · " + form.value.host;
  pending.value = true;
  hint.value = "";
  try {
    const args = {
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
    open.value = false;
    pass.value = "";
    search.value = "";
    const c = ws.saved.find((v) => v.id === id);
    if (c) await ws.connect(c, !current);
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
    aria-label="数据库连接"
  >
    <div class="side-heading">
      <strong class="brand"
        ><img :src="icon" alt="" draggable="false" />DataHub</strong
      ><span class="spacer" /><button title="刷新对象" @click="refresh">
        <RefreshCw /></button
      ><button title="新建连接" @click="newConnection()"><Plus /></button>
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
        <button class="group" @click="toggle(g.id)">
          <component :is="expanded(g.id) ? ChevronDown : ChevronRight" />{{
            g.label
          }}<span class="spacer" />{{ g.items.length }}
        </button>
        <div v-if="expanded(g.id)" v-for="c in g.items" :key="c.id">
          <div
            class="node"
            @contextmenu.stop.prevent="connectionMenu($event, c)"
          >
            <button
              class="node-name"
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
                      ws.status[c.id] && !ws.status[c.id].startsWith('上次'),
                  }"
              /></span>
              <b
                :style="{
                  color: prefs[c.id]?.color
                    ? 'var(--' + prefs[c.id]?.color + ')'
                    : undefined,
                }"
                >{{ prefs[c.id]?.favorite ? "★ " : ""
                }}{{ prefs[c.id]?.folder ? prefs[c.id]?.folder + " / " : ""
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
              <button title="移除连接" @click="remove(c)"><Trash2 /></button>
            </div>
          </div>
          <div v-if="ws.catalogs[c.id] && expanded(c.id)">
            <button class="branch" @click="toggle(c.id + '-tables')">
              <component
                class="arrow"
                :is="expanded(c.id + '-tables') ? ChevronDown : ChevronRight"
              /><FolderOpen />{{
                typeOf(c) === "mongo"
                  ? "集合"
                  : typeOf(c) === "redis"
                    ? "键空间"
                    : "表与视图"
              }}
              <small>{{ objects(c).length }}</small>
            </button>
            <div v-if="expanded(c.id + '-tables')" class="objects">
              <button
                v-for="o in objects(c).slice(0, limits[c.id] || 200)"
                :key="o"
                :title="'预览 ' + mask(o)"
                :class="{
                  chosen:
                    ws.tab?.id === c.id &&
                    (o === ws.tab.name ||
                      (c.id === 'demo' &&
                        ws.tab.name === '订单明细' &&
                        o === 'orders')),
                }"
                @contextmenu.stop.prevent="objectMenu($event, c, o)"
                @click="ws.preview(c, o)"
              >
                <component
                  :is="
                    typeOf(c) === 'redis'
                      ? KeyRound
                      : typeOf(c) === 'mongo'
                        ? FileJson2
                        : view(c, o)
                          ? Eye
                          : Table2
                  "
                /><span>{{ mask(o) }}</span>
              </button>
              <button
                v-if="objects(c).length > (limits[c.id] || 200)"
                @click="limits[c.id] = (limits[c.id] || 200) + 200"
              >
                加载更多对象…
              </button>
              <p v-if="ws.catalogs[c.id].truncated">
                目录达上限，已列前 2 万项
              </p>
              <p v-if="!objects(c).length">暂无可见对象</p>
            </div>
          </div>
        </div>
      </div>
      <p v-if="!groups.length">没有匹配的对象</p>
      <button class="group samples" @click="toggle('examples')">
        <component
          :is="expanded('examples') ? ChevronDown : ChevronRight"
        />示例查询
      </button>
      <template v-if="expanded('examples')"
        ><button
          class="sample"
          v-for="e in examples.filter((x) => matches(x.name))"
          :key="e.name"
          @click="
            ws.create('demo', e.name, e.sql);
            ws.run();
          "
        >
          <FileCode2 />{{ e.name }}
        </button></template
      >
    </div>
    <button class="add" @click="newConnection()">
      <Plus />新建连接 <kbd>{{ shortcut("⌘ N") }}</kbd>
    </button>
  </aside>
  <a-modal
    v-model:open="open"
    :title="editing ? '编辑连接 · ' + engines[form.kind][0] : '新建连接'"
    centered
    :keyboard="!pending"
    width="620px"
    :footer="null"
    :mask-closable="false"
    :closable="!pending"
  >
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
      <label
        >主机<a-input v-model:value="form.host" autocomplete="off"
      /></label>
      <label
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
        :disabled="!available"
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
.unlock-fields {
  display: grid;
  row-gap: var(--pad);
}
</style>
