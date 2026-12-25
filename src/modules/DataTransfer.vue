<script setup lang="ts">
import TableCompare from "./table-compare.vue";
import { targetLabel } from "../api/client";
import { computed, reactive, ref } from "vue";
import {
  Modal as AModal,
  Select as ASelect,
  Alert as AAlert,
  InputPassword as AInputPassword,
  Empty as AEmpty,
  Button as AButton,
  Result as AResult,
} from "ant-design-vue";
import { ArrowRight, Database, ShieldCheck } from "lucide-vue-next";
import { useWorkspace } from "../stores/workspace";
import { mask } from "../api/privacy";
import {
  api,
  names,
  titleOf,
  type Connection,
  type Result,
} from "../api/client";
interface Column {
  name: string;
  type: string;
  size: number;
  scale: number;
}
interface Plan {
  token: string;
  count: number;
  columns: Column[];
  mapping: Column[];
}
const ws = useWorkspace(),
  opened = ref(false),
  busy = ref(false),
  problem = ref(""),
  pass = ref(""),
  plan = ref<Plan>(),
  written = ref(0);
const sides = ["source", "destination"] as const;
const ids = reactive({ source: "", destination: "" });
const tables = reactive({ source: "", destination: "" });
const choices = computed(() =>
  ws.connections.filter(
    (c) =>
      c.id !== "demo" &&
      !!ws.catalogs[c.id] &&
      ["postgres", "mysql"].includes(c.profile.kind) &&
      !!c.profile.database,
  ),
);
const selected = (side: (typeof sides)[number]) =>
  choices.value.find((c) => c.id === ids[side]);
const label = (c: Connection) =>
  c.profile.name +
  " / " +
  [c.profile.database, c.profile.schema].filter(Boolean).join(" / ") +
  " · " +
  titleOf(c);
const options = computed(() =>
  choices.value.map((c) => ({ label: label(c), value: c.id })),
);
const pairs = ref<{ source: string; destination: string }[]>([]);
type Job = {
  source: string;
  destination: string;
  mapping: Record<string, string>;
};
const queue = ref<Job[]>([]),
  summary = ref<string[]>([]),
  done = ref(false);
const selectedTables = ref<string[]>([]),
  creation = ref("");
const sources = computed(() =>
  (ws.catalogs[ids.source]?.objects ?? []).filter(
    (o) => ws.objectKind(ids.source, o) === "table",
  ),
);
function addSelected() {
  const targets = ws.catalogs[ids.destination];
  const jobs = selectedTables.value.map((source) => {
    const name = source.split(".").at(-1);
    const matches = targets.objects.filter(
      (o) =>
        o.split(".").at(-1) === name &&
        ws.objectKind(ids.destination, o) === "table",
    );
    return {
      source,
      destination: matches.length === 1 ? matches[0] : "",
      mapping: {},
    };
  });
  if (
    jobs.some((j) => !j.destination) ||
    new Set([...queue.value, ...jobs].map((j) => j.destination)).size !==
      queue.value.length + jobs.length
  ) {
    problem.value = "缺少唯一同名目标表或队列中已有此表，请逐表配置";
    return;
  }
  queue.value.push(...jobs);
  tables.source = tables.destination = "";
  selectedTables.value = [];
  pairs.value = [];
  problem.value = "";
}
async function planTable() {
  const dst = selected("destination");
  if (!dst || !tables.source || busy.value) return;
  busy.value = true;
  creation.value = "";
  problem.value = "";
  try {
    const result = await api<Result>("execute", {
      id: ids.source,
      action: "describe",
      requestId: crypto.randomUUID(),
      text: tables.source,
    });
    const fields = result.fields ?? [];
    const q = dst.profile.kind === "mysql" ? String.fromCharCode(96) : '"';
    const quote = (s: string) => q + s.replaceAll(q, q + q) + q;
    const mapping = job().mapping;
    const col = (s: string) =>
      quote(Object.hasOwn(mapping, s) ? mapping[s] : s);
    const pk = fields.filter((f) => f.primary);
    if (!pk.length) throw Error("缺少主键，无法生成可核对的目标表");
    const lines = fields.map((f) => {
      const type = f.type
        .toUpperCase()
        .replace(/^INT(?:\(\d+\))?$/, "INTEGER")
        .replace(/^CHARACTER VARYING/, "VARCHAR")
        .replace(/^NUMERIC/, "DECIMAL");
      if (
        !/^(INTEGER|SMALLINT|BIGINT|DATE|TEXT|VARCHAR\(\d+\)|DECIMAL\(\d+,\s*\d+\))$/.test(
          type,
        ) ||
        f.generated
      )
        throw Error("存在生成列或不支持自动转换的类型，请手动设计目标表");
      return col(f.name) + " " + type + (f.nullable ? "" : " NOT NULL");
    });
    creation.value = mask(
      "CREATE TABLE " +
        quote(tables.source.split(".").at(-1)!) +
        " (\n  " +
        [
          ...lines,
          "PRIMARY KEY (" + pk.map((f) => col(f.name)).join(", ") + ")",
        ].join(",\n  ") +
        "\n);",
    );
  } catch (e) {
    problem.value = String(e);
  } finally {
    busy.value = false;
  }
}
function job(): Job {
  const mapping = Object.fromEntries(
    pairs.value.map((p) => [p.source.trim(), p.destination.trim()]),
  );
  if (
    Object.keys(mapping).length !== pairs.value.length ||
    Object.entries(mapping).some(([a, b]) => !a || !b)
  )
    throw Error("请检查字段映射是否重复或为空");
  return { ...tables, mapping };
}
function enqueue() {
  try {
    const task = job();
    if (queue.value.some((j) => j.destination === task.destination)) {
      problem.value = "目标表已在队列中";
      return;
    }
    queue.value.push(task);
    tables.source = tables.destination = "";
    pairs.value = [];
    problem.value = "";
  } catch (e) {
    problem.value = String(e);
  }
}
function next() {
  const j = queue.value.shift();
  if (!j) return;
  tables.source = j.source;
  tables.destination = j.destination;
  pairs.value = Object.entries(j.mapping).map(([source, destination]) => ({
    source,
    destination,
  }));
  written.value = 0;
  done.value = false;
}
function change(side: (typeof sides)[number], id: string) {
  creation.value = "";
  selectedTables.value = [];
  ids[side] = id;
  pairs.value = [];
  queue.value = [];
  tables[side] = "";
  problem.value = "";
}
function show(connection?: string, object?: string) {
  creation.value = "";
  selectedTables.value = [];
  opened.value = true;
  queue.value = [];
  summary.value = [];
  pairs.value = [];
  done.value = false;
  written.value = 0;
  problem.value = "";
  pass.value = "";
  plan.value = undefined;
  ids.source =
    choices.value.find((c) => c.id === (connection || ws.current.id))?.id ??
    choices.value[0]?.id ??
    "";
  ids.destination =
    options.value.find((c) => c.value !== ids.source)?.value ?? ids.source;
  tables.source =
    object ?? (ws.tab?.id === ids.source ? (ws.tab.object ?? "") : "");
  if (ws.objectKind(ids.source, tables.source) !== "table") tables.source = "";
  tables.destination = "";
}
defineExpose({ show });
function reset() {
  if (busy.value) return;
  if (plan.value)
    void api("transfer_discard", { token: plan.value.token }).catch(() => {});
  plan.value = undefined;
  pass.value = "";
  problem.value = "";
}
function close() {
  if (!busy.value) {
    reset();
    opened.value = false;
  }
}
const ready = computed(
  () =>
    !!(ids.source && ids.destination && tables.source && tables.destination) &&
    !(ids.source === ids.destination && tables.source === tables.destination),
);
async function submit() {
  if (busy.value || !ready.value || done.value) return;
  busy.value = true;
  problem.value = "";
  try {
    if (!plan.value) {
      plan.value = await api<Plan>("transfer_preview", {
        request: {
          ...ids,
          mapping: job().mapping,
          sourceTable: tables.source,
          destinationTable: tables.destination,
        },
      });
    } else {
      if (!pass.value.trim()) return;
      const result = await api<{ written: number }>("transfer_apply", {
        token: plan.value.token,
        password: pass.value,
      });
      written.value = result.written;
      done.value = true;
      summary.value.push(
        tables.source +
          " → " +
          tables.destination +
          " · 预检 " +
          plan.value.count +
          " / 写入 " +
          result.written,
      );
      plan.value = undefined;
      ws.invalidate(ids.destination, tables.destination);
    }
  } catch (e) {
    problem.value = String(e);
    if (plan.value && !problem.value.includes("密码不正确")) {
      summary.value.push(
        tables.source +
          " → " +
          tables.destination +
          " · 已读取 " +
          plan.value.count +
          " 行，写入结果请到回收站核对",
      );
      plan.value = undefined;
      problem.value += "。再次传输前请核对目标表。";
    }
  } finally {
    pass.value = "";
    busy.value = false;
  }
}
</script>
<template>
  <a-modal
    title="数据传输"
    :open="opened"
    :width="720"
    :mask-closable="false"
    :closable="!busy"
    :keyboard="!busy"
    @cancel="close"
    destroy-on-close
  >
    <a-result
      v-if="done"
      status="success"
      :title="'成功追加 ' + written + ' 行'"
      :sub-title="tables.source + ' → ' + tables.destination"
    />
    <a-empty
      v-else-if="!choices.length"
      description="请先连接 MySQL 或 PostgreSQL，并指定数据库。"
    />
    <template v-else>
      <div class="route">
        <template v-for="side in sides" :key="side">
          <ArrowRight v-if="side === 'destination'" class="arrow" />
          <div class="endpoint">
            <strong
              ><Database />{{ side === "source" ? "源表" : "目标表"
              }}<small>{{
                names[selected(side)?.profile.env ?? ""]
              }}</small></strong
            >
            <template v-if="!plan">
              <a-select
                :aria-label="side === 'source' ? '源连接' : '目标连接'"
                :value="ids[side] || undefined"
                placeholder="选择连接"
                :options="options"
                :disabled="busy"
                @change="(v) => change(side, String(v))"
              />
              <a-select
                :aria-label="side === 'source' ? '源表' : '目标表'"
                :value="tables[side] || undefined"
                placeholder="选择数据表"
                :disabled="busy || !ids[side]"
                show-search
                option-filter-prop="label"
                :options="
                  (ws.catalogs[ids[side]]?.objects ?? [])
                    .filter(
                      (name) => ws.objectKind(ids[side], name) === 'table',
                    )
                    .map((name) => ({
                      label: name,
                      value: name,
                    }))
                "
                @change="
                  (v) => {
                    creation = '';
                    pairs = [];
                    tables[side] = String(v);
                    problem = '';
                  }
                "
                not-found-content="没有表，请检查当前数据库和权限"
                ><template #suffixIcon>⌄</template></a-select
              >
            </template>
            <template v-else>
              <span
                >{{ selected(side)?.profile.name }} /
                {{ selected(side)?.profile.database }}</span
              >
              <b>{{ tables[side] }}</b>
            </template>
            <small v-if="selected(side)"
              >{{ selected(side)?.profile.username }}@{{
                targetLabel(selected(side)!.profile)
              }}</small
            >
          </div>
        </template>
      </div>
      <div v-if="!plan" class="queue">
        <TableCompare
          v-if="ready && !busy && selected('source') && selected('destination')"
          :key="JSON.stringify([ids, tables])"
          :source="selected('source')!"
          :target="selected('destination')!"
          :left="tables.source"
          :right="tables.destination"
        />
        <details v-if="ids.destination && ids.source">
          <summary>批量选择同名表</summary>
          <a-select
            mode="multiple"
            style="width: 100%"
            :disabled="busy"
            v-model:value="selectedTables"
            :options="sources.map((value) => ({ value, label: value }))"
          />
          <button
            :disabled="busy || !selectedTables.length"
            @click="addSelected"
          >
            加入同名表队列
          </button>
        </details>
        <template
          v-if="ids.destination && tables.source && !tables.destination"
        >
          <button @click="planTable" :disabled="busy">
            缺少目标表？预览建表 SQL
          </button>
          <div v-if="creation">
            只预览基本字段和主键，未含默认值、索引及其他约束，不会执行。
            <pre>{{ creation }}</pre>
          </div></template
        >
        <details>
          <summary>自定义字段映射 · 未指定的字段同名匹配</summary>
          <div v-for="(pair, i) in pairs" :key="i">
            <input v-model="pair.source" placeholder="源字段" /> →
            <input v-model="pair.destination" placeholder="目标字段" /><button
              @click="pairs.splice(i, 1)"
            >
              移除
            </button>
          </div>
          <button
            :disabled="busy"
            @click="pairs.push({ source: '', destination: '' })"
          >
            ＋ 添加映射
          </button>
        </details>
        <button :disabled="!ready || busy" @click="enqueue">
          ＋ 加入多表队列
        </button>
        <div v-for="(j, i) in queue" :key="i">
          {{ j.source }} → {{ j.destination }}
          <button :disabled="busy" @click="queue.splice(i, 1)">移除</button>
        </div>
        <a-button
          v-if="queue.length"
          :disabled="busy || !!tables.source || !!tables.destination"
          @click="next"
          >载入队首任务</a-button
        >
      </div>
      <template v-if="plan">
        <div class="transfer-fields">
          <div v-for="(col, i) in plan.columns" :key="col.name">
            <span
              >{{ col.name }} <small>{{ col.type }}</small></span
            ><ArrowRight /><span
              >{{ plan.mapping[i].name }}
              <small>{{ plan.mapping[i].type }}</small></span
            >
          </div>
        </div>
        <a-alert
          type="warning"
          show-icon
          :message="
            '向 ' +
            tables.destination +
            ' 追加 ' +
            plan.count +
            ' 行 · ' +
            plan.columns.length +
            ' 个字段'
          "
          description="预检 5 分钟有效。提交前加密备份待传数据（含敏感字段）7 天。可在回收站按主键对账，不会自动删除目标行。"
        />
        <p class="verify"><ShieldCheck />输入目标连接密码确认写入</p>
        <a-input-password
          placeholder="目标数据库密码"
          v-model:value="pass"
          :disabled="busy"
          autocomplete="off"
        />
      </template>
      <a-alert
        v-else
        type="info"
        show-icon
        message="按映射追加到已有表，单表冲突整批回滚"
        description="切换连接会重置队列。每表独立确认与提交，已完成的表不会随其他表回滚。每张表最多 1 万行、20 万个单元格、400 万字符。可跨环境传输。不会覆盖、清空或自动创建表。"
      />
      <p role="alert" v-if="problem" class="failure">{{ problem }}</p>
    </template>
    <div v-for="s in summary" :key="s">{{ s }}</div>
    <template #footer>
      <a-button v-if="done && queue.length" @click="next"
        >下一张表（剩余 {{ queue.length }}）</a-button
      >
      <div class="buttons">
        <a-button v-if="plan" :disabled="busy" @click="reset"
          >返回修改</a-button
        >
        <span class="spacer" />
        <a-button :disabled="busy" @click="close">{{
          done || !choices.length ? "完成" : "取消"
        }}</a-button>
        <a-button
          v-if="!done && choices.length"
          type="primary"
          :loading="busy"
          :disabled="!ready || (!!plan && !pass.trim())"
          @click="submit"
          >{{
            plan
              ? busy
                ? "正在传输"
                : "确认追加 " + plan.count + " 行"
              : busy
                ? "正在预检"
                : "预检数据"
          }}</a-button
        >
      </div>
    </template>
  </a-modal>
</template>
<style scoped>
.queue {
  padding-block: var(--gap);
  font-size: var(--small);
}
.queue button {
  color: var(--accent);
  margin: var(--gap);
}
.queue input {
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: var(--sm);
  padding: var(--sm);
  color: var(--ink);
}

.route,
.transfer-fields > div {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
  align-items: center;
  gap: var(--lg);
}
.route {
  margin: var(--xl) 0 var(--lg);
}
.endpoint {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--pad);
  background: var(--wash);
  border: 1px solid var(--line);
  padding: var(--lg);
  border-radius: var(--pad);
  overflow-wrap: anywhere;
  align-self: stretch;
}
strong,
.buttons,
.verify {
  display: flex;
  align-items: center;
  gap: var(--gap);
}
strong small {
  margin-left: auto;
  font-weight: 400;
}
small,
.transfer-fields svg {
  color: var(--secondary);
  font-size: var(--small);
}
strong svg,
.arrow,
.verify svg {
  color: var(--accent);
}
.transfer-fields {
  overflow: auto;
  max-height: calc(var(--row) * 5);
  margin-bottom: var(--lg);
}
.transfer-fields > div {
  padding: var(--gap) var(--lg);
  border-bottom: 1px solid var(--line);
  overflow-wrap: anywhere;
}
.verify {
  margin: var(--lg) 0 var(--gap);
}
.failure {
  margin: var(--pad) 0;
}
.buttons {
  padding-top: var(--gap);
}
</style>
