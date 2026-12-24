<script setup lang="ts">
import { ref, reactive, onMounted, onBeforeUnmount } from "vue";
import {
  Modal,
  Modal as AModal,
  Input as AInput,
  Textarea as ATextarea,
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
} from "lucide-vue-next";
import { api } from "../../api/client";
import { mask } from "../../api/privacy";
const props = defineProps<{ session: string; target: string }>();
type Row = { name: string; dir: boolean; size?: number; mode?: string };
type Listing = { path: string; root?: string; rows: Row[] };
const panes = reactive<Listing[]>([
  { path: "", rows: [] },
  { path: "", rows: [] },
]);
const sides = ["本机", "远端"],
  remote = ref(""),
  busy = ref(""),
  error = ref(""),
  doc = ref<{ name: string; text: string; version: string }>(),
  mode = ref(""),
  permissions = ref<Row>();
let mounted = true;
function call<T>(action: string, params: Record<string, string> = {}) {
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
    error.value = String(e);
    message.error(String(e));
  } finally {
    busy.value = "";
  }
}
async function list(i: number, path = panes[i].path, choose = false) {
  const result = await call<Listing>(
    i ? "list" : choose ? "choose" : "local",
    i ? { remote: path } : { local: path },
  );
  if (!result) return;
  result.rows.sort(
    (a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name),
  );
  panes[i] = result;
  if (i) remote.value = result.path;
}
function load(i: number, path?: string, choose = false) {
  void task("正在读取目录", () => list(i, path, choose));
}
function up(i: number) {
  const path = panes[i].path;
  load(i, path.split("/").slice(0, -1).join("/") || (i ? "/" : ""));
}
function open(i: number, row: Row) {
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
      name: row.name,
    });
    doc.value = { ...r, name: row.name };
  });
}
function transfer(i: number, row: Row) {
  if (row.dir || busy.value) return;
  if (!panes[0].root || !panes[1].path) {
    message.info("请先选择本机文件夹并打开远端目录");
    return;
  }
  const action = i ? "下载" : "上传";
  const dest = [
    i
      ? [panes[0].root, panes[0].path].filter(Boolean).join("/")
      : panes[1].path,
    row.name,
  ].join("/");
  Modal.confirm({
    title: action + "文件",
    content: mask(props.target + " · " + dest) + "。同名文件不会被覆盖。",
    okText: action,
    onOk: () =>
      task("正在" + action, async () => {
        const { bytes } = await call<{ bytes: number }>(
          i ? "download" : "upload",
          { name: row.name },
        );
        message.success(action + "完成 · " + bytes + " B");
        await list(1 - i);
      }),
  });
}
function save() {
  const d = doc.value;
  if (!d) return;
  Modal.confirm({
    title: "确认保存远端文件？",
    content:
      mask(props.target + " · " + panes[1].path + "/" + d.name) +
      "。保存前会在同一目录备份原文件，备份需自行清理。",
    okText: "备份并保存",
    onOk: () =>
      task("正在保存", async () => {
        const { backup } = await call<{ backup: string }>("save", { ...d });
        doc.value = undefined;
        message.success("已保存，备份路径 " + mask(backup), 6);
        await list(1);
      }),
  });
}
function chmod() {
  const row = permissions.value;
  if (!row || !/^([0-7]{3})$/.test(mode.value)) {
    message.error("请输入三位八进制权限");
    return;
  }
  void task("正在修改权限", async () => {
    await call("chmod", { name: row.name, mode: mode.value });
    permissions.value = undefined;
    await list(1);
  });
}
const drag = ref<{ from: number; row: Row }>(),
  over = ref(-1);
function end() {
  drag.value = undefined;
  over.value = -1;
}
function drop(i: number) {
  const d = drag.value;
  end();
  if (d && d.from !== i) transfer(d.from, d.row);
}
onMounted(() => {
  load(1);
  window.addEventListener("pointerup", end);
  window.addEventListener("blur", end);
});
onBeforeUnmount(() => {
  mounted = false;
  window.removeEventListener("pointerup", end);
  window.removeEventListener("blur", end);
});
</script>
<template>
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
          <ArrowUp /></button
        ><button
          title="刷新目录"
          :disabled="!!busy || (!i && !pane.root)"
          @click="load(i)"
        >
          <RefreshCw />
        </button>
      </header>
      <div class="rows">
        <div v-for="row in pane.rows" :key="row.name" class="op-line file-row">
          <button
            class="op-grow filename"
            :title="mask(row.name)"
            @dblclick="open(i, row)"
            @keydown.enter.prevent="open(i, row)"
            @pointerdown.left="!row.dir && (drag = { from: i, row })"
          >
            <component :is="row.dir ? FolderOpen : FileText" /><span>{{
              mask(row.name)
            }}</span>
          </button>
          <small v-if="!row.dir">{{ row.size?.toLocaleString() }} B</small>
          <button
            v-if="i && row.mode"
            title="修改权限"
            @click="
              permissions = row;
              mode = row.mode;
            "
          >
            {{ row.mode }}
          </button>
          <button v-if="i && !row.dir" title="在线编辑" @click="open(i, row)">
            <Pencil />
          </button>
          <button
            v-if="!row.dir"
            :disabled="!!busy"
            :title="i ? '下载' : '上传'"
            @click="transfer(i, row)"
          >
            <component :is="i ? Download : Upload" />
          </button>
        </div>
        <p v-if="!pane.rows.length">
          {{
            !i && !pane.root
              ? "选择本机目录后，可在两栏间拖拽文件"
              : busy || "当前目录为空"
          }}
        </p>
      </div>
    </div>
    <small v-if="busy || error" class="notice" role="status">{{
      busy || error
    }}</small>
    <a-modal
      v-if="doc"
      open
      :title="'在线编辑 · ' + mask(doc.name)"
      width="72%"
      :mask-closable="false"
      :confirm-loading="!!busy"
      ok-text="保存"
      @ok="save"
      @cancel="!busy && (doc = undefined)"
    >
      <a-textarea
        aria-label="远端文件内容"
        v-model:value="doc.text"
        :rows="16"
        spellcheck="false"
        class="editor-file"
        :disabled="!!busy"
      />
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
        {{ mask(target + " · " + panes[1].path + "/" + permissions.name) }} ·
        原权限 {{ permissions.mode }}
      </p>
      <a-input v-model:value="mode" aria-label="八进制权限" :maxlength="3" />
    </a-modal>
  </div>
</template>
<style scoped>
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
.editor-file {
  font-family: var(--mono);
  tab-size: 2;
}
</style>
