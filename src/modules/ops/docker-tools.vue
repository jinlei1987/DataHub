<script setup lang="ts">
import ComposeProject from "./compose-project.vue";
import ComposeSources from "./compose-sources.vue";
import { computed, onMounted, ref, reactive } from "vue";
import {
  Input as AInput,
  Textarea as ATextarea,
  Select as ASelect,
  message,
} from "ant-design-vue";
import {
  Folder,
  File,
  ArrowUp,
  RefreshCw,
  Loader2,
  Download,
  Upload,
} from "lucide-vue-next";
import { mask } from "../../api/privacy";
import { useOps, type Asset } from "../../stores/ops";
import { preview, request, scrub, type Container } from "./docker-client";
const titles = {
  images: "镜像",
  projects: "Compose",
  networks: "网络",
  volumes: "存储卷",
  files: "容器文件",
  create: "新建容器",
  rebuild: "重建容器",
};
const props = defineProps<{
  page: keyof typeof titles;
  asset: Asset;
  rows: Container[];
  current?: Container;
}>();
const emit = defineEmits<{ busy: [value: boolean]; updated: [id?: string] }>();
const hub = useOps();
const list = ref<string[][]>([]),
  details = ref<string[][]>(),
  busy = ref(false),
  error = ref(""),
  name = ref(""),
  image = ref(""),
  path = ref("/"),
  editing = ref(""),
  text = ref(""),
  rev = ref(""),
  search = ref(""),
  report = ref("");
const cfg = reactive({
  name: props.page === "rebuild" ? props.current?.name || "" : "",
  image: props.page === "rebuild" ? props.current?.image || "" : "",
  ports: "",
  mounts: "",
  env: "",
  restart: "no",
});
const headings = {
  images: ["仓库", "标签", "大小", "创建时间", "镜像 ID"],
  projects: ["项目", "状态", "主机配置路径"],
  networks: ["网络", "驱动", "范围", "ID"],
  volumes: ["卷名", "驱动", "空间占用", "引用数"],
  files: ["文件"],
  create: [],
  rebuild: [],
};
const filtered = computed(() =>
  list.value.filter((row) =>
    row.join(" ").toLowerCase().includes(search.value.trim().toLowerCase()),
  ),
);
const members = computed(() =>
  props.rows.filter((c) => c.compose && c.compose === name.value),
);
const project = computed(() => props.page === "projects");
const files = computed(() => props.page === "files");
const creating = computed(
  () => props.page === "create" || props.page === "rebuild",
);
const associated = computed(
  () => props.page === "networks" || props.page === "volumes",
);
const target = computed(() =>
  [hub.caption(props.asset), props.asset.env, hub.describe(props.asset)].join(
    " · ",
  ),
);
const source = ref("");
const overview = ref("");
function filename(row: string[]) {
  return (path.value === "/" ? "" : path.value) + "/" + row[1];
}
function tag(row: string[]) {
  return row[0] === "<none>" || row[1] === "<none>"
    ? row[4]
    : row[0] + ":" + row[1];
}
function up() {
  return path.value.slice(0, path.value.lastIndexOf("/")) || "/";
}
async function run(
  action: string,
  options: Record<string, unknown> = {},
  label = "",
  subject = "",
) {
  if (busy.value) return;
  busy.value = true;
  emit("busy", true);
  error.value = report.value = "";
  const id = files.value || action === "rebuild" ? props.current?.id || "" : "";
  let refresh = false,
    update = false,
    selected: string | undefined;
  try {
    if (
      label &&
      !(await preview(
        label,
        target.value +
          "\n" +
          (id ? props.current?.name + " · " + id.slice(0, 12) + "\n" : "") +
          subject,
      ))
    )
      return;
    const r = await request(props.asset.id, action, id, options);
    if (r.cancelled) return;
    if (action === props.page && !creating.value) {
      list.value = r.rows || [];
      if (files.value) {
        path.value = String(options.path);
        editing.value = "";
        text.value = "";
        search.value = "";
      }
      if (associated.value) {
        name.value = "";
        details.value = undefined;
      }
    } else if (action === "network" || action === "volume") {
      name.value = String(options.name);
      details.value = r.rows || [];
    } else if (
      action === "read" ||
      action === "composeOpen" ||
      action === "projectRead"
    ) {
      // 编辑器只绑定原文。脱敏仅用于日志、错误和确认弹窗，避免把替换符写回文件。
      source.value = action === "projectRead" ? String(options.name) : "";
      if (source.value) name.value = source.value;
      text.value = r.text ?? "";
      editing.value = r.file || String(options.path);
      rev.value = r.revision || "";
    } else if (r.results) {
      report.value = r.results
        .map(
          (v) =>
            (members.value.find((c) => c.id === v.id)?.name ||
              v.id.slice(0, 12)) +
            " · " +
            (v.ok ? "完成" : v.error),
        )
        .join("\n");
    } else {
      if (action === "composeSave") source.value = "";
      if (r.revision) rev.value = r.revision;
      if (r.file && !source.value) editing.value = r.file;
      message.success(
        label + "完成" + (r.backup ? " · 已保留 " + mask(r.backup) : ""),
        6,
      );
      if (creating.value) {
        selected = r.created;
        update = true;
      } else
        refresh = ["pull", "removeImage", "load", "upload", "deploy"].includes(
          action,
        );
    }
  } catch (e) {
    error.value = scrub(String(e));
  } finally {
    busy.value = false;
    emit("busy", false);
  }
  if (refresh) load();
  if (update) emit("updated", selected);
}
function load() {
  if (!creating.value)
    void run(props.page, files.value ? { path: path.value } : {});
}
function changeGroup(action: string, label: string) {
  const ids = members.value.map((c) => c.id);
  void run(
    action,
    { name: name.value, ids },
    label,
    name.value +
      " · 将影响当前项目的以下容器\n" +
      members.value.map((r) => r.name + " · " + r.id.slice(0, 12)).join("\n"),
  );
}
function create() {
  void run(
    props.page,
    { ...cfg },
    titles[props.page],
    cfg.name +
      " · " +
      cfg.image +
      "\n端口发布至所有网卡 · " +
      (cfg.ports || "无") +
      "\n挂载 · " +
      (cfg.mounts || "无") +
      "\n重启策略 · " +
      cfg.restart +
      (props.page === "rebuild"
        ? "\n将停止并重命名旧容器，仅使用当前表单和镜像默认配置。"
        : ""),
  );
}
onMounted(load);
</script>
<template>
  <ComposeProject
    v-if="overview"
    :asset-id="asset.id"
    :project="overview"
    @close="overview = ''"
    @open="
      overview = '';
      $emit('updated', $event);
    "
  />
  <section class="container-detail dk-tools">
    <header class="op-line">
      <h2>
        {{ titles[page]
        }}<template v-if="files"> · {{ mask(current?.name || "") }}</template>
      </h2>
      <template v-if="!creating"
        ><small>{{ list.length }} 项</small><span class="spacer" /><input
          class="op-text"
          type="search"
          v-model="search"
          aria-label="筛选资源"
          placeholder="筛选资源" /><button
          :disabled="busy"
          @click="load"
          aria-label="刷新资源"
        >
          <RefreshCw :class="{ 'op-loader': busy }" /></button
      ></template>
    </header>
    <div v-if="error" role="alert" class="ops-note failure">{{ error }}</div>
    <div v-if="busy" class="op-line" role="status">
      <Loader2 class="op-loader" />正在处理，请稍候…
    </div>
    <fieldset :disabled="busy">
      <div v-if="creating" class="dk-config">
        <p class="ops-note">
          {{ mask(target) }} ·
          仅使用目标引擎已有镜像。端口发布至所有网卡，挂载可访问主机数据。
        </p>
        <p v-if="page === 'rebuild'" class="ops-note failure">
          仅采用本表单和镜像默认值，原环境、端口、卷、网络和启动参数不会自动复制。旧容器停止后改名保留。回退前须先停止新容器。
        </p>
        <label
          >容器名称<a-input
            v-model:value="cfg.name"
            :disabled="page === 'rebuild'"
            placeholder="web"
        /></label>
        <label
          >镜像<a-input v-model:value="cfg.image" placeholder="nginx:alpine"
        /></label>
        <label
          >端口映射 · 每行一条<a-textarea
            v-model:value="cfg.ports"
            :rows="3"
            placeholder="8080:80"
        /></label>
        <label
          >挂载 · 每行一条<a-textarea
            v-model:value="cfg.mounts"
            :rows="3"
            placeholder="data:/data 或 /srv/site:/site:ro"
        /></label>
        <label
          >环境变量 · 每行一个 KEY=VALUE<a-textarea
            v-model:value="cfg.env"
            spellcheck="false"
            autocapitalize="off"
            autocorrect="off"
            :rows="3"
            autocomplete="off"
            placeholder="MODE=demo"
        /></label>
        <label
          >重启策略<a-select
            v-model:value="cfg.restart"
            :disabled="busy"
            :options="
              ['no', 'always', 'unless-stopped', 'on-failure'].map((value) => ({
                value,
                label: value,
              }))
            "
        /></label>
        <div class="op-line">
          <button
            class="play"
            :disabled="busy || !cfg.image || !cfg.name"
            @click="create"
          >
            预览并{{ page === "create" ? "创建" : "重建" }}
          </button>
        </div>
      </div>
      <template v-else>
        <div v-if="page === 'images'" class="op-line">
          <input
            class="op-text"
            aria-label="镜像名称"
            v-model.trim="image"
            placeholder="仓库/镜像:标签"
          /><button
            class="play"
            :disabled="!image || busy"
            @click="
              run('pull', { image }, '拉取镜像', image + ' · 可能更新同名标签')
            "
          >
            <Download />拉取</button
          ><button
            @click="
              run(
                'load',
                {},
                '导入镜像',
                '从本机选择镜像归档，可能更新同名标签',
              )
            "
          >
            <Upload />导入
          </button>
        </div>
        <div v-if="files" class="op-line">
          <button
            :disabled="path === '/'"
            aria-label="上级目录"
            @click="run('files', { path: up() })"
          >
            <ArrowUp /></button
          ><code>{{ mask(path) }}</code
          ><span class="spacer" /><button
            @click="
              run('upload', { path }, '上传文件', path + ' · 不覆盖同名文件')
            "
          >
            <Upload />上传文件
          </button>
        </div>
        <div v-if="files && editing" class="editor">
          <strong>{{ mask(editing) }}</strong><a-textarea
            :rows="14"
            v-model:value="text"
            autocomplete="off"
            autocapitalize="off"
            autocorrect="off"
            spellcheck="false"
          />
          <div class="op-line">
            <button
              @click="
                editing = '';
                text = '';
              "
            >
              关闭编辑</button
            ><button
              class="play"
              :disabled="busy"
              @click="
                run(
                  'write',
                  { path: editing, text, revision: rev },
                  '备份并保存',
                  editing,
                )
              "
            >
              备份并保存
            </button>
          </div>
        </div>
        <div v-else class="dk-scroll">
          <table>
            <thead>
              <tr>
                <th v-for="h in headings[page]" :key="h">{{ h }}</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="r in filtered"
                :key="r.join(':')"
                :class="{ picked: name && name === r[0] }"
              >
                <template v-if="files"
                  ><td>
                    <button
                      :disabled="r[0] === 'link'"
                      @click="
                        run(r[0] === 'dir' ? 'files' : 'read', {
                          path: filename(r),
                        })
                      "
                    >
                      <component :is="r[0] === 'dir' ? Folder : File" />{{
                        mask(r[1])
                      }}
                    </button>
                  </td>
                  <td>
                    <button
                      v-if="r[0] === 'file'"
                      @click="
                        run(
                          'download',
                          { path: filename(r) },
                          '下载文件',
                          filename(r),
                        )
                      "
                    >
                      下载</button
                    ><small v-else-if="r[0] === 'link'">符号链接</small>
                  </td></template
                >
                <template v-else
                  ><td v-for="(cell, i) in r" :key="i">
                    <ComposeSources
                      v-if="project && i === 2 && cell.includes(',')"
                      :paths="cell"
                    />
                    <template v-else>{{
                      page === "images" && i === 4
                        ? cell.replace("sha256:", "").slice(0, 12)
                        : mask(cell)
                    }}</template>
                  </td>
                  <td>
                    <div class="op-line">
                      <template v-if="page === 'images'"
                        ><button
                          @click="
                            run('save', { image: tag(r) }, '导出镜像', tag(r))
                          "
                        >
                          导出</button
                        ><button
                          class="danger"
                          @click="
                            run(
                              'removeImage',
                              { image: tag(r), revision: r[4] },
                              '删除镜像',
                              tag(r) +
                                ' · ' +
                                r[4].slice(0, 19) +
                                ' · 非强制，不清理父镜像',
                            )
                          "
                        >
                          删除
                        </button></template
                      >
                      <template v-else-if="project">
                        <button :disabled="busy" @click="overview = r[0]">
                          项目详情</button
                        ><button
                          @click="
                            name = r[0];
                            report = '';
                          "
                        >
                          选择</button
                        ><button
                          v-if="!r[2].includes(',')"
                          :disabled="!r[2] || r[2] === '-'"
                          @click="
                            run(
                              'projectRead',
                              { name: r[0], path: r[2] },
                              '读取项目配置',
                              r[0] + ' · ' + r[2] + ' · 请确认路径可信',
                            )
                          "
                        >
                          打开配置</button
                        ><small
                          v-else
                          title="在容器页选择服务，点击「更新与回滚」"
                          >多文件只读</small
                        ></template
                      >
                      <button
                        v-else
                        @click="
                          run(page === 'networks' ? 'network' : 'volume', {
                            name: r[0],
                          })
                        "
                      >
                        关联容器
                      </button>
                    </div>
                  </td></template
                >
              </tr>
            </tbody>
          </table>
          <p v-if="!filtered.length && !busy" class="ops-note">暂无匹配项</p>
        </div>
        <template v-if="associated && details"
          ><h3>{{ mask(name) }} · 关联容器</h3>
          <table>
            <thead>
              <tr>
                <th>容器</th>
                <th>{{ page === "networks" ? "IPv4" : "挂载位置" }}</th>
                <th>{{ page === "networks" ? "IPv6" : "读写" }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="r in details" :key="r.join(':')">
                <td>{{ mask(r[0]) }}</td>
                <td>{{ mask(r[1]) }}</td>
                <td>
                  {{
                    page === "networks"
                      ? r[2]
                      : r[2] === "true"
                        ? "读写"
                        : "只读"
                  }}
                </td>
              </tr>
            </tbody>
          </table>
          <p v-if="!details.length">未关联容器</p></template
        >
        <div v-if="project" class="editor">
          <div class="op-line">
            <input
              class="op-text"
              v-model.trim="name"
              aria-label="Compose 项目名"
              placeholder="Compose 项目名"
            /><button
              :disabled="!members.length"
              @click="changeGroup('composeRestart', '重启项目')"
            >
              重启项目</button
            ><button
              :disabled="!members.length"
              @click="changeGroup('composeStop', '停止项目')"
            >
              停止项目
            </button>
          </div>
          <pre v-if="report">{{ scrub(report) }}</pre>
          <p class="ops-note">
            可打开项目配置、本机 YAML 或粘贴配置。部署时相对路径以目标主机的
            Docker CLI 工作目录为准，建议使用绝对路径。
          </p>
          <div class="op-line">
            <button @click="run('composeOpen')">打开本机配置</button
            ><small>{{ mask(editing) }}</small>
          </div>
          <a-textarea
            v-model:value="text"
            autocomplete="off"
            autocapitalize="off"
            autocorrect="off"
            :rows="12"
            spellcheck="false"
            placeholder="services:"
          />
          <div class="op-line">
            <button
              :disabled="!text"
              @click="
                run(
                  'composeSave',
                  { text, revision: rev },
                  '保存本机配置',
                  '覆盖原配置前将备份',
                )
              "
            >
              保存配置
            </button>
            <button
              v-if="source"
              :disabled="source !== name || !text"
              @click="
                run(
                  'projectWrite',
                  { name, path: editing, text, revision: rev },
                  '备份并写入项目配置',
                  name + ' · ' + editing,
                )
              "
            >
              写回项目
            </button>
            <button
              class="play"
              :disabled="!name || !text"
              @click="
                run(
                  'deploy',
                  { name, text },
                  '部署 Compose',
                  name +
                    ' · 将校验并部署当前配置。可能替换服务，配置可访问主机。',
                )
              "
            >
              预览部署
            </button>
          </div>
        </div>
      </template>
    </fieldset>
  </section>
</template>
<style scoped>
.dk-tools {
  display: flex;
  flex-direction: column;
  gap: var(--lg);
}
fieldset,
.editor,
.dk-config,
.dk-config label {
  display: flex;
  flex-direction: column;
  min-width: 0;
  gap: var(--pad);
  border: none;
  padding: 0;
  margin: 0;
}
fieldset:disabled {
  pointer-events: none;
  opacity: 0.65;
}
.dk-config {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  max-width: var(--op-chat);
}
.dk-config p,
.dk-config .op-line {
  grid-column: 1/-1;
  margin: 0;
}
.dk-config label {
  gap: var(--gap);
}
.op-line {
  flex-wrap: wrap;
}
button.danger {
  color: var(--red);
}
.dk-scroll {
  overflow: auto;
  max-height: 50vh;
}
table {
  width: 100%;
  border-collapse: collapse;
  text-align: left;
  font-size: var(--font);
}
th,
td {
  padding: var(--gap) var(--pad);
  border-bottom: 1px solid var(--line);
  overflow-wrap: anywhere;
}
th {
  color: var(--secondary);
  background: var(--wash);
  position: sticky;
  top: 0;
}
td:last-child {
  white-space: nowrap;
  width: 1%;
}
td .op-line {
  flex-wrap: nowrap;
}
td button {
  color: var(--accent);
}
.picked {
  background: var(--tint);
}
textarea,
code {
  font-family: var(--mono);
  overflow-wrap: anywhere;
}
</style>
