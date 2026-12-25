<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  Modal as AModal,
  Button as AButton,
  InputPassword as AInputPassword,
  Segmented as ASegmented,
  Select as ASelect,
  Spin as ASpin,
  Progress as AProgress,
  Alert as AAlert,
} from "ant-design-vue";
import { Database, ShieldCheck } from "lucide-vue-next";
import { Channel } from "@tauri-apps/api/core";
import { api, names, titleOf, type Connection } from "../api/client";
import { mask } from "../api/privacy";
import { useWorkspace } from "../stores/workspace";

type Action =
  "list" | "backup" | "preview" | "restore" | "native" | "inspect" | "extract";
interface Report {
  tables?: string[];
  database?: string;
  mode?: string;
  rows?: number;
  token?: string;
  created?: number;
  format?: string;
  bytes?: number;
}
interface Status {
  phase: string;
  done: number;
  total: number;
  rows: number;
}
const ws = useWorkspace();
const connection = ref<Connection>(),
  open = ref(false),
  job = ref(""),
  error = ref(""),
  success = ref(""),
  progress = ref<Status>();
const panel = ref("备份"),
  method = ref("jdbc"),
  mode = ref("both"),
  scope = ref("全部普通表"),
  tables = ref<string[]>([]),
  chosen = ref<string[]>([]);
const pass = ref(""),
  again = ref(""),
  password = ref(""),
  preview = ref<Report>();
const modes: Record<string, string> = {
  both: "结构和数据",
  schema: "仅结构",
  data: "仅数据",
};
const methods = computed(() => [
  { label: "JDBC · 内置", value: "jdbc" },
  ...(panel.value === "备份"
    ? [
        { label: "本机官方工具", value: "local" },
        ...(connection.value?.profile.tunnel
          ? [{ label: "SSH 主机上的官方工具", value: "remote" }]
          : []),
      ]
    : [{ label: "解密原生导出文件", value: "local" }]),
]);
const jdbc = computed(() => method.value === "jdbc");
const saving = computed(() => panel.value === "备份");
const selected = computed(
  () => saving.value && jdbc.value && scope.value === "选择表",
);
const labels: Record<Action, string> = {
  list: "读取目录",
  backup: "选择位置并备份",
  native: "选择位置并导出",
  preview: "选择备份并预览",
  inspect: "选择原生文件并校验",
  restore: "确认恢复",
  extract: "另存为明文",
};
const next = computed<Action>(() =>
  saving.value
    ? jdbc.value
      ? "backup"
      : "native"
    : preview.value
      ? jdbc.value
        ? "restore"
        : "extract"
      : jdbc.value
        ? "preview"
        : "inspect",
);
const valid = computed(
  () =>
    Array.from(pass.value).length >= 8 &&
    pass.value.length <= 256 &&
    (!saving.value || pass.value === again.value) &&
    (!selected.value || chosen.value.length > 0) &&
    (next.value !== "restore" || !!password.value),
);
function reset() {
  pass.value = again.value = password.value = error.value = success.value = "";
  preview.value = undefined;
}
watch(panel, () => {
  method.value = "jdbc";
  reset();
});
watch(method, reset);
watch(pass, () => {
  preview.value = undefined;
  password.value = "";
  if (pass.value) success.value = "";
});
function show(c: Connection, table?: string) {
  connection.value = c;
  reset();
  panel.value = "备份";
  method.value = "jdbc";
  mode.value = "both";
  tables.value = [];
  chosen.value = table ? [table] : [];
  scope.value = table ? "选择表" : "全部普通表";
  open.value = true;
  if (table) void run("list");
}
defineExpose({ show });
function close() {
  if (job.value) return;
  open.value = false;
  reset();
}
function changeScope(value: string | number) {
  if (value === "选择表" && !tables.value.length) void run("list");
}
const summary = (data: Report) =>
  data.format
    ? data.format.toUpperCase() + " · " + data.bytes?.toLocaleString() + " 字节"
    : [
        mask(data.database || ""),
        modes[data.mode || ""],
        data.tables?.length + " 张表",
        data.rows?.toLocaleString() + " 行",
      ].join(" · ");
async function cancel() {
  await api("cancel_database_backup", { job: job.value }).catch(() => {
    error.value = "取消失败，请等待任务结束";
  });
}
async function run(action: Action) {
  const c = connection.value;
  if (!c || job.value || (action !== "list" && !valid.value)) return;
  const id = crypto.randomUUID();
  job.value = id;
  error.value = success.value = "";
  progress.value = undefined;
  try {
    const channel = new Channel<Status>();
    channel.onmessage = (event) => {
      if (job.value === id) progress.value = event;
    };
    const data = await api<Report>("database_backup", {
      request: {
        action,
        job: id,
        id: c.id,
        mode: mode.value,
        tables: selected.value ? chosen.value : [],
        passphrase: action === "list" ? "" : pass.value,
        password: action === "restore" ? password.value : "",
        remote: action === "native" && method.value === "remote",
        token: preview.value?.token || "",
      },
      progress: channel,
    });
    if (action === "list") {
      tables.value = data.tables || [];
      chosen.value = chosen.value.filter((t) => tables.value.includes(t));
      if (!tables.value.length) error.value = "当前库没有可备份的普通表";
    } else if (action === "preview" || action === "inspect")
      preview.value = data;
    else {
      reset();
      success.value =
        {
          backup: "备份已保存",
          native: "原生导出已加密保存",
          restore: "恢复完成",
          extract: "已保存明文文件",
        }[action] +
        " · " +
        summary(data);
    }
  } catch (e) {
    error.value = String(e);
    if (error.value === "需要重新认证") {
      open.value = false;
      reset();
      ws.login = c;
    }
    if (action === "restore" || action === "extract") {
      preview.value = undefined;
      password.value = "";
    }
  } finally {
    job.value = "";
    progress.value = undefined;
    if (action === "restore") {
      ws.invalidate(c.id);
      void ws.connect(c);
    }
  }
}
</script>

<template>
  <AModal
    :open="open"
    title="备份与恢复"
    :closable="!job"
    :keyboard="!job"
    :mask-closable="false"
    destroy-on-close
    @cancel="close"
  >
    <section v-if="connection" class="archive">
      <div class="target">
        <Database :size="18" /><strong
          >{{ mask(connection.profile.name) }} /
          {{ mask(connection.profile.database) }}</strong
        >
        <span
          >{{ titleOf(connection) }} · {{ names[connection.profile.env]
          }}{{ connection.profile.tunnel ? " · SSH" : "" }}</span
        >
      </div>
      <ASegmented
        v-model:value="panel"
        block
        :disabled="!!job"
        :options="['备份', '恢复']"
      />
      <label
        >{{ saving ? "备份方式" : "文件类型"
        }}<ASelect v-model:value="method" :disabled="!!job" :options="methods"
      /></label>
      <template v-if="saving && jdbc">
        <div class="pair">
          <label
            >备份范围<ASegmented
              v-model:value="scope"
              block
              :disabled="!!job"
              :options="['全部普通表', '选择表']"
              @change="changeScope"
          /></label>
          <label
            >备份内容<ASelect
              v-model:value="mode"
              :disabled="!!job"
              :options="
                Object.entries(modes).map(([value, label]) => ({
                  value,
                  label,
                }))
              "
          /></label>
        </div>
        <ASelect
          v-if="selected"
          v-model:value="chosen"
          mode="multiple"
          :disabled="!!job"
          :max-tag-count="3"
          placeholder="搜索表名，可多选"
          :options="tables.map((value) => ({ value, label: value }))"
        />
        <small
          >生成加密的 .opsbak
          文件。仅覆盖普通表，选表时请包含外键依赖。视图、函数、账号和权限不在范围内。</small
        >
      </template>
      <small v-else-if="jdbc"
        >请在目标连接中选择 .opsbak
        文件。含结构的备份需要空库，仅数据备份需要结构一致的空表。MySQL
        中断后可能保留已建对象。</small
      >
      <small v-else-if="saving"
        >使用{{
          method === "remote"
            ? "已验证 SSH 主机上的工具和远端已有数据库凭据"
            : "本机已有的工具"
        }}运行
        {{
          connection.profile.kind === "mysql" ? "mysqldump" : "pg_dump"
        }}，整库导出为 .opsnative。该格式仅支持解密后用官方工具恢复。</small
      >
      <small v-else
        >选择 .opsnative 文件，核验后可另存为明文 SQL
        或自定义归档。此操作不会写入数据库。</small
      >
      <div :class="{ pair: saving }">
        <label
          >备份口令<AInputPassword
            v-model:value="pass"
            :disabled="!!job"
            autocomplete="new-password"
            placeholder="至少 8 个字符"
            :maxlength="256"
        /></label>
        <label v-if="saving"
          >确认口令<AInputPassword
            v-model:value="again"
            :disabled="!!job"
            autocomplete="new-password"
            placeholder="再输入一次"
            :maxlength="256"
        /></label>
      </div>
      <small v-if="saving" :class="{ warn: again && pass !== again }">{{
        again && pass !== again
          ? "两次输入的口令不一致"
          : "请单独保管备份口令，遗失后无法找回。"
      }}</small>
      <template v-if="preview">
        <div class="review">
          <strong
            ><ShieldCheck :size="16" /> 已校验 · {{ summary(preview) }}</strong
          >
          <small
            >{{ new Date(preview.created!).toLocaleString() }} · 预览 5
            分钟内有效</small
          >
          <div v-if="preview.tables" class="names">
            {{ preview.tables.map(mask).join("、") }}
          </div>
        </div>
        <label v-if="jdbc"
          >目标数据库密码<AInputPassword
            v-model:value="password"
            :disabled="!!job"
            autocomplete="off"
            placeholder="重新验证后将再次确认目标"
        /></label>
      </template>
      <div v-if="job" role="status">
        <ASpin size="small" />
        {{
          progress
            ? progress.phase +
              " · " +
              progress.done +
              " / " +
              progress.total +
              " 张表 · " +
              progress.rows.toLocaleString() +
              " 行"
            : "正在处理…"
        }}
        <AProgress
          v-if="progress"
          :percent="(100 * progress.done) / Math.max(1, progress.total)"
          :show-info="false"
          status="active"
        />
      </div>
      <AAlert v-if="error" show-icon type="warning" :message="error" />
      <AAlert v-if="success" show-icon type="success" :message="success" />
    </section>
    <template #footer>
      <AButton v-if="job" @click="cancel">取消任务</AButton>
      <template v-else>
        <AButton @click="close">关闭</AButton>
        <AButton v-if="selected && !tables.length" @click="run('list')"
          >重新读取</AButton
        >
        <AButton type="primary" :disabled="!valid" @click="run(next)">{{
          labels[next]
        }}</AButton>
      </template>
    </template>
  </AModal>
</template>
<style scoped>
.archive,
.review,
.archive label {
  display: grid;
  gap: var(--gap);
  grid-template-columns: minmax(0, 1fr);
}
.archive {
  gap: var(--pad);
  padding-block: var(--gap);
  color: var(--text);
  font-size: var(--font);
  max-height: 65vh;
  overflow: auto;
}
.target,
.review {
  background: var(--wash);
  border-radius: var(--radius);
  padding: var(--pad);
}
.target,
.review strong {
  display: flex;
  align-items: center;
  gap: var(--gap);
  color: var(--ink);
  overflow-wrap: anywhere;
}
.target span {
  margin-left: auto;
  flex-shrink: 0;
}
.target span,
.archive small {
  font-size: var(--small);
  color: var(--secondary);
  line-height: 1.6;
}
.archive .warn {
  color: var(--amber);
}
.review svg,
.target svg {
  color: var(--accent);
  flex-shrink: 0;
}
.names {
  overflow: auto;
  max-height: calc(3 * var(--row));
  overflow-wrap: anywhere;
}
.pair {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--pad);
}
</style>
