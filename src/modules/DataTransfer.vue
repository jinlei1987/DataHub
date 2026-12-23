<script setup lang="ts">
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
import { api, names, titleOf, type Connection } from "../api/client";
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
  ws.saved.filter(
    (c) =>
      !!ws.catalogs[c.id] &&
      ["postgres", "mysql"].includes(c.profile.kind) &&
      !!c.profile.database &&
      c.profile.env !== "prod",
  ),
);
const selected = (side: (typeof sides)[number]) =>
  choices.value.find((c) => c.id === ids[side]);
const label = (c: Connection) =>
  c.profile.name + " / " + c.profile.database + " · " + titleOf(c);
function options(side: (typeof sides)[number]) {
  return choices.value
    .filter(
      (c) =>
        side === "source" || c.profile.env === selected("source")?.profile.env,
    )
    .map((c) => ({ label: label(c), value: c.id }));
}
function change(side: (typeof sides)[number], id: string) {
  ids[side] = id;
  tables[side] = "";
  problem.value = "";
  if (
    side === "source" &&
    selected("source")?.profile.env !== selected("destination")?.profile.env
  ) {
    ids.destination = "";
    tables.destination = "";
  }
}
function show() {
  opened.value = true;
  written.value = 0;
  problem.value = "";
  pass.value = "";
  plan.value = undefined;
  ids.source =
    choices.value.find((c) => c.id === ws.current.id)?.id ??
    choices.value[0]?.id ??
    "";
  ids.destination =
    options("destination").find((c) => c.value !== ids.source)?.value ??
    ids.source;
  tables.source = "";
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
  if (busy.value || !ready.value || written.value) return;
  busy.value = true;
  problem.value = "";
  try {
    if (!plan.value) {
      plan.value = await api<Plan>("transfer_preview", {
        request: {
          ...ids,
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
      plan.value = undefined;
      ws.invalidate(ids.destination);
    }
  } catch (e) {
    problem.value = String(e);
    if (plan.value && !problem.value.includes("密码不正确")) {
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
      v-if="written"
      status="success"
      :title="'成功追加 ' + written + ' 行'"
      :sub-title="tables.source + ' → ' + tables.destination"
    />
    <a-empty
      v-else-if="!choices.length"
      description="请先连接本地或测试环境的 MySQL 或 PostgreSQL，并指定数据库。"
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
                :options="options(side)"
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
                  (ws.catalogs[ids[side]]?.objects ?? []).map((name) => ({
                    label: name,
                    value: name,
                  }))
                "
                @change="
                  (v) => {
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
                selected(side)?.profile.host
              }}:{{ selected(side)?.profile.port }}</small
            >
          </div>
        </template>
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
          description="写入预检时的原始数据，含敏感字段。快照 5 分钟有效。成功后无法从回收站撤销。"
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
        message="按同名字段追加到已有表，冲突时整批回滚"
        description="每次传输一张表，最多 1 万行、20 万个单元格、400 万字符。两端必须为同一环境。不会覆盖、清空或自动创建表。"
      />
      <p role="alert" v-if="problem" class="failure">{{ problem }}</p>
    </template>
    <template #footer>
      <div class="buttons">
        <a-button v-if="plan" :disabled="busy" @click="reset"
          >返回修改</a-button
        >
        <span class="spacer" />
        <a-button :disabled="busy" @click="close">{{
          written || !choices.length ? "完成" : "取消"
        }}</a-button>
        <a-button
          v-if="!written && choices.length"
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
