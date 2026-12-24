<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import {
  AutoComplete as AAutoComplete,
  Checkbox as ACheckbox,
  Modal as AModal,
  Textarea as ATextarea,
  Input as AInput,
  message,
} from "ant-design-vue";
import {
  Braces,
  ChevronDown,
  ChevronRight,
  Folder,
  History,
  Info,
  LockKeyhole,
  Play,
  Plus,
  Server,
  SquareTerminal,
  Star,
} from "lucide-vue-next";
import { api, names } from "../../api/client";
import { useOps, type Asset } from "../../stores/ops";
import { mask } from "../../api/privacy";
const props = defineProps<{ asset: Asset; session: string }>(),
  hub = useOps();
type Item = { group: string; name: string; command: string };
type Outcome = {
  id: string;
  result: {
    error?: string;
    code?: number;
    output?: string;
    truncated?: boolean;
  };
};
const storage = "ssh-commands-v1:" + props.asset.project;
const saved = ref<Item[]>([]),
  name = ref(""),
  group = ref(""),
  saving = ref(false),
  draftName = ref(""),
  draftGroup = ref(""),
  collapsed = ref(new Set<string>()),
  gutter = ref<HTMLElement>(),
  loadFailed = ref(false),
  command = ref(""),
  params = ref<Record<string, string>>({}),
  targets = ref([props.session]),
  busy = ref(false),
  ready = ref(false),
  review = ref(false),
  results = ref<Outcome[]>([]),
  show = ref(false);
const groups = computed(() =>
  [...new Set(saved.value.map((x) => x.group))].sort(),
);
const groupOptions = computed(() =>
  [...new Set(["常用", ...groups.value])].map((value) => ({
    value,
    label: mask(value),
  })),
);
const overwrites = computed(() =>
  saved.value.some(
    (i) =>
      i.name === draftName.value.trim() &&
      i.group === (draftGroup.value.trim() || "常用"),
  ),
);
const lineNumbers = computed(() =>
  command.value
    .split("\n")
    .map((_, index) => index + 1)
    .join("\n"),
);
function syncLines(event: Event) {
  if (gutter.value)
    gutter.value.scrollTop = (event.target as HTMLTextAreaElement).scrollTop;
}
function toggleGroup(key: string) {
  if (collapsed.value.has(key)) collapsed.value.delete(key);
  else collapsed.value.add(key);
}
const slots = computed(() => [
  ...new Set(
    Array.from(
      command.value.matchAll(/\{\{([\p{L}_][\p{L}\d_]*)\}\}/gu),
      (m) => m[1],
    ),
  ),
]);
const expanded = computed(() =>
  slots.value.reduce(
    (cmd, key) =>
      cmd.replaceAll("{{" + key + "}}", () => params.value[key] || ""),
    command.value,
  ),
);
watch(command, () => (params.value = {}));
const hosts = computed(() => {
  const chosen = new Map<string, string>([[props.asset.id, props.session]]);
  for (const h of hub.shells)
    if (!chosen.has(h.assetId)) chosen.set(h.assetId, h.session);
  return hub.state.assets
    .filter(
      (a) =>
        a.kind === "ssh" &&
        a.env === props.asset.env &&
        a.project === props.asset.project &&
        chosen.has(a.id),
    )
    .map((a) => ({
      id: a.id,
      session: chosen.get(a.id)!,
      name: a.name,
      label: mask(a.name + " · " + hub.describe(a)),
    }));
});
const selected = computed(() =>
  hosts.value.filter((h) => targets.value.includes(h.session)),
);
const encoder = new TextEncoder();
let version: string | null = null;
async function book(seal: boolean, data: number[]) {
  return api<number[]>("ssh_book", { session: props.session, seal, data });
}
async function load() {
  try {
    version = localStorage.getItem(storage);
    saved.value = version
      ? JSON.parse(
          new TextDecoder().decode(
            new Uint8Array(await book(false, JSON.parse(version))),
          ),
        )
      : [];
    ready.value = true;
    loadFailed.value = false;
  } catch {
    ready.value = false;
    loadFailed.value = true;
    message.error("无法读取项目收藏，已禁止覆盖");
  }
}
onMounted(load);
function openFavorite() {
  draftName.value = name.value;
  draftGroup.value = group.value;
  saving.value = true;
}
async function favorite() {
  if (busy.value || !ready.value || !saving.value) return;
  const item = {
    group: draftGroup.value.trim() || "常用",
    name: draftName.value.trim(),
    command: command.value,
  };
  if (!item.name || !item.command.trim()) {
    message.info("请填写名称和命令");
    return;
  }
  if (item.group.length > 32 || item.name.length > 64) {
    message.info("命令名称最多 64 个字符，分组最多 32 个字符");
    return;
  }
  busy.value = true;
  try {
    const next = [
      ...saved.value.filter(
        (x) => x.group !== item.group || x.name !== item.name,
      ),
      item,
    ];
    const cipher = JSON.stringify(
      await book(true, Array.from(encoder.encode(JSON.stringify(next)))),
    );
    if (localStorage.getItem(storage) !== version) {
      await load();
      message.info("收藏已刷新，请检查后重新保存");
      return;
    }
    localStorage.setItem(storage, cipher);
    version = cipher;
    saved.value = next;
    name.value = item.name;
    group.value = item.group;
    collapsed.value.delete(item.group);
    saving.value = false;
    message.success("已加密保存到当前项目");
  } catch (e) {
    message.error(mask(String(e)));
  } finally {
    busy.value = false;
  }
}
function select(i?: Item) {
  name.value = i?.name || "";
  group.value = i?.group || "";
  command.value = i?.command || "";
  params.value = {};
}
function preview() {
  if (!command.value.trim() || !selected.value.length) {
    message.info("请填写命令并选择主机");
    return;
  }
  if (
    slots.value.some(
      (k) => !/^[-\p{L}\d_.:/@]+$/u.test(params.value[k] || ""),
    ) ||
    expanded.value.includes("{{")
  ) {
    message.warning("请填写全部参数，仅支持字母、数字、中文和 _ . : / @ -");
    return;
  }
  if (encoder.encode(expanded.value).length > 8192) {
    message.warning("替换参数后的命令不能超过 8192 字节");
    return;
  }
  review.value = true;
}
// 预览后发生断连或目标变化，必须重新核对，不能替换成另一会话继续提交。
watch([() => selected.value.map((h) => h.session).join(","), expanded], () => {
  if (review.value && !busy.value) review.value = false;
});
async function run() {
  if (!review.value || busy.value || !selected.value.length) return;
  busy.value = true;
  try {
    results.value = await api<Outcome[]>("ssh_batch", {
      session: props.session,
      targets: selected.value.map((h) => h.session),
      command: expanded.value,
    });
    review.value = false;
    show.value = true;
  } catch (e) {
    message.error(mask(String(e)));
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <div class="commands">
    <aside aria-label="命令收藏">
      <header class="op-line">
        <Star /><b>我的收藏</b><span class="spacer" />
        <button title="新建命令" aria-label="新建命令" @click="select()">
          <Plus />
        </button>
      </header>
      <p v-if="loadFailed">无法解密，已禁止覆盖。</p>
      <p v-else-if="ready && !groups.length">
        保存常用命令后，可在这里按组查找。
      </p>
      <section v-for="g in groups" :key="g">
        <button
          class="group-toggle"
          :aria-expanded="!collapsed.has(g)"
          @click="toggleGroup(g)"
        >
          <component
            :is="collapsed.has(g) ? ChevronRight : ChevronDown"
          /><Folder /><span>{{ mask(g) }}</span>
          <small>{{ saved.filter((i) => i.group === g).length }}</small>
        </button>
        <template v-if="!collapsed.has(g)">
          <button
            v-for="i in saved.filter((x) => x.group === g)"
            :key="i.name"
            :class="{ chosen: name === i.name && group === i.group }"
            class="favorite"
            @click="select(i)"
          >
            <SquareTerminal /><span>{{ mask(i.name) }}</span>
          </button>
        </template>
      </section>
    </aside>
    <section class="command-body">
      <header class="op-line">
        <SquareTerminal /><b>{{ name ? mask(name) : "新建命令" }}</b>
        <span class="spacer" />
        <small class="hint" title="独立命令通道，不继承终端当前目录"
          ><Info />独立命令通道</small
        >
        <button v-if="results.length" @click="show = true">
          <History />上次结果
        </button>
        <button
          class="save"
          :disabled="busy || !ready || !command.trim()"
          @click="openFavorite"
        >
          <Star />保存收藏
        </button>
      </header>
      <div class="editor">
        <div aria-hidden="true" class="lines" ref="gutter">
          {{ lineNumbers }}
        </div>
        <a-textarea
          v-model:value="command"
          aria-label="命令模板"
          :maxlength="8192"
          placeholder="例如 df -h {{目录}}　请勿写入口令或令牌"
          spellcheck="false"
          autocapitalize="off"
          autocomplete="off"
          wrap="off"
          @scroll="syncLines"
        />
      </div>
      <div v-if="slots.length" class="op-line params">
        <Braces />
        <label v-for="key in slots" :key="key"
          >{{ key
          }}<a-input
            v-model:value="params[key]"
            :aria-label="'参数 ' + key"
            size="small"
        /></label>
      </div>
      <footer class="op-line">
        <small class="env"><Server />{{ names[asset.env] }}</small>
        <div class="hosts" aria-label="目标主机">
          <a-checkbox
            v-for="h in hosts"
            :key="h.session"
            :title="h.label"
            :checked="targets.includes(h.session)"
            @change="
              (e) =>
                (targets = e.target.checked
                  ? [...targets, h.session]
                  : targets.filter((id) => id !== h.session))
            "
          >
            {{ mask(h.name) }}
          </a-checkbox>
        </div>
        <button
          class="play"
          :disabled="busy || !selected.length || !command.trim()"
          @click="preview"
        >
          <Play />预览执行 · {{ selected.length }}
        </button>
      </footer>
    </section>
    <a-modal
      v-model:open="saving"
      title="保存收藏"
      :mask-closable="false"
      :closable="!busy"
      :keyboard="!busy"
      :ok-text="overwrites ? '覆盖收藏' : '保存'"
      :confirm-loading="busy"
      :ok-button-props="{ disabled: !draftName.trim() }"
      :cancel-button-props="{ disabled: busy }"
      @ok="favorite"
    >
      <div class="ops-form">
        <label class="wide"
          >命令名称<a-input
            v-model:value="draftName"
            aria-label="命令名称"
            :maxlength="64"
            placeholder="例如 查看磁盘用量"
            autofocus
        /></label>
        <label class="wide"
          >命令分组<a-auto-complete
            v-model:value="draftGroup"
            @keydown.esc.stop
            :options="groupOptions"
            placeholder="选择或输入分组，默认常用"
        /></label>
        <div class="ops-note op-line">
          <LockKeyhole />{{
            overwrites
              ? "该分组已有同名命令，保存后将覆盖。"
              : "仅加密保存命令模板，参数值不会保存。"
          }}
        </div>
      </div>
    </a-modal>
    <a-modal
      v-model:open="review"
      title="确认执行命令"
      ok-text="确认执行"
      :mask-closable="false"
      :closable="!busy"
      :keyboard="!busy"
      :confirm-loading="busy"
      :cancel-button-props="{ disabled: busy }"
      :ok-button-props="{ disabled: !selected.length }"
      @ok="run"
    >
      <p>
        {{ mask(hub.projectName(asset.project)) }} · {{ names[asset.env] }} ·
        {{ selected.length }} 台主机
      </p>
      <p v-for="h in selected" :key="h.id">{{ h.label }}</p>
      <pre>{{ expanded }}</pre>
      <div class="ops-note">
        命令以远端账号权限执行，无法撤销。超时不会自动重试。
      </div>
    </a-modal>
    <a-modal v-model:open="show" title="执行结果" :footer="null" width="64%">
      <section v-for="row in results" :key="row.id">
        <b
          >{{
            mask(
              hub.state.assets.find((a) => a.id === row.id)?.name ||
                "已关闭主机",
            )
          }}
          · {{ row.result.error || "退出码 " + row.result.code }}</b
        >
        <pre
          >{{ mask(row.result.output || "")
          }}{{ row.result.truncated ? "（已截断）" : "" }}</pre>
      </section>
    </a-modal>
  </div>
</template>
<style scoped>
.commands {
  --rule: 1px solid var(--line);
  display: grid;
  grid-template-columns: clamp(var(--op-field), 21%, var(--op-input)) minmax(
      0,
      1fr
    );
  height: 100%;
  container: commands / inline-size;
  background: var(--bg);
}
aside,
.command-body {
  min-width: 0;
  min-height: 0;
  overflow: auto;
}
aside {
  background: var(--wash);
  border-right: var(--rule);
}
header {
  height: calc(var(--row) + var(--gap));
  flex: none;
  padding-inline: var(--pad) var(--gap);
  color: var(--ink);
}
aside header {
  position: sticky;
  top: 0;
  background: var(--wash);
}
aside p {
  font-size: var(--small);
  color: var(--secondary);
  margin: var(--pad);
  line-height: 1.8;
}
aside section {
  padding-inline: var(--sm);
}
aside section button {
  width: 100%;
  justify-content: flex-start;
  gap: var(--tree-gap);
}
aside section button span,
header b {
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}
aside section small {
  margin-left: auto;
}
.group-toggle {
  font-size: var(--small);
  font-weight: 550;
}
.group-toggle svg:first-child {
  --icon: var(--font);
}
.favorite {
  padding-left: var(--op-indent);
}
.favorite svg,
header > svg,
.save {
  color: var(--accent);
}
.command-body {
  display: flex;
  flex-direction: column;
}
.command-body header {
  padding-inline: var(--pad) var(--gap);
}
header button,
.hint,
.env {
  font-size: var(--small);
  gap: var(--sm);
  --icon: var(--font);
}
.hint,
.env {
  display: inline-flex;
  align-items: center;
  white-space: nowrap;
}
.editor {
  display: flex;
  flex: 1;
  min-height: calc(3 * var(--xl));
  overflow: hidden;
  background: var(--top);
  border-block: var(--rule);
}
.editor:focus-within {
  border-color: var(--accent);
}
.editor textarea,
.lines {
  font: var(--font)/var(--xl) var(--mono);
  padding: var(--gap) var(--pad);
  height: 100%;
  min-height: 0;
}
.lines {
  color: var(--subtle);
  background: var(--wash);
  border-right: var(--rule);
  text-align: right;
  overflow: hidden;
  white-space: pre;
  flex: none;
}
.editor textarea {
  min-width: 0;
  background: transparent;
  color: var(--ink);
  border: none;
  box-shadow: none;
  outline: none;
  border-radius: 0;
  resize: none;
  white-space: pre;
  overflow: auto;
  tab-size: 2;
}
.params {
  flex-wrap: wrap;
  padding: var(--gap) var(--pad);
  border-bottom: var(--rule);
  max-height: var(--op-preview);
  overflow: auto;
  flex: none;
}
.params label {
  display: flex;
  gap: var(--gap);
  align-items: center;
  overflow-wrap: anywhere;
  min-width: 0;
  max-width: 100%;
}
.params input {
  width: var(--op-field);
}
footer {
  padding: var(--gap) var(--pad);
  flex: none;
}
.hosts {
  display: flex;
  flex: 1;
  align-items: center;
  gap: var(--pad);
  overflow: auto;
  min-width: 0;
  padding: var(--sm);
}
.hosts .ant-checkbox-wrapper {
  white-space: nowrap;
  font-size: var(--small);
  margin-inline-start: 0;
}
footer button {
  font-size: var(--small);
  padding-inline: var(--pad);
}
pre {
  font: var(--font) var(--mono);
  background: var(--wash);
  padding: var(--pad);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}
@container commands (max-width:760px) {
  .hint {
    display: none;
  }
  footer,
  header {
    gap: var(--sm);
    padding-inline: var(--gap);
  }
}
</style>
