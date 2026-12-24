<script setup lang="ts">
import { targetLabel } from "../api/client";
import { ref, nextTick, computed, onBeforeUnmount } from "vue";
import {
  Modal as AModal,
  InputPassword as AInputPassword,
  message,
} from "ant-design-vue";
import { ArrowRight } from "lucide-vue-next";
import { api, names, type Result } from "../api/client";
import { mask } from "../api/privacy";
import { differences } from "../api/schema";
import { useWorkspace } from "../stores/workspace";
const ws = useWorkspace();
const busy = ref(false),
  open = ref(false),
  problem = ref(""),
  password = ref("");
const latest = ref("");
async function compare() {
  const tab = ws.tab;
  if (!tab || busy.value) return;
  busy.value = true;
  try {
    const server = await api<Result>("execute", {
      action: "describe",
      text: tab.object,
      id: tab.id,
      requestId: crypto.randomUUID(),
    });
    const changes = differences(
      tab.result?.definitions ?? [],
      server.definitions ?? [],
    );
    latest.value =
      "字段数量 " +
      (tab.result?.definitions?.length ?? 0) +
      " → " +
      (server.definitions?.length ?? 0) +
      "\n" +
      mask(
        changes
          .map(
            (c) =>
              c.edit.name +
              " · " +
              c.changes
                .map(([label, a, b]) => label + " " + a + " → " + b)
                .join("，"),
          )
          .join("\n") || "未发现可比较的字段变动，请核对字段数量与顺序",
      );
  } catch (e) {
    message.error(String(e));
  } finally {
    busy.value = false;
  }
}
const plan = ref<{ token: string; sql: string }>();
const changes = computed(() =>
  differences(ws.tab?.result?.definitions ?? [], ws.tab?.schemaDraft ?? []),
);
function release() {
  const token = plan.value?.token;
  plan.value = undefined;
  password.value = "";
  if (token)
    void api("edit_discard", { token }).catch(() =>
      message.warning("未能立即释放预览，5 分钟后失效"),
    );
}
onBeforeUnmount(release);
function cancel() {
  if (busy.value) return;
  release();
  open.value = false;
}
async function save() {
  const tab = ws.tab,
    r = tab?.result;
  if (
    !tab ||
    !r?.schemaVersion ||
    !ws.canDesign ||
    !changes.value.length ||
    open.value ||
    busy.value
  )
    return;
  const edits = changes.value.map((c) => c.edit);
  if (edits.some((f) => !f.name.trim())) {
    message.warning("请填写字段名");
    return;
  }
  latest.value = "";
  busy.value = true;
  open.value = true;
  problem.value = "";
  try {
    const change = {
      table: tab.object,
      kind: "schema",
      column: edits.length === 1 ? edits[0].name : edits.length + " 个字段",
      version: r.schemaVersion,
      edits,
    };
    const preview = await api<{ token: string; sql: string }>("edit_preview", {
      id: tab.id,
      change,
    });
    if (ws.tab !== tab || tab.result !== r) {
      await api("edit_discard", { token: preview.token });
      throw Error("当前表已变化，请重新核对");
    }
    plan.value = preview;
  } catch (e) {
    problem.value = String(e);
  } finally {
    busy.value = false;
  }
}
async function commit() {
  const tab = ws.tab,
    p = plan.value;
  if (busy.value || !tab || !p || !password.value.trim()) return;
  busy.value = true;
  problem.value = "";
  try {
    await api("edit_apply", { token: p.token, password: password.value });
    plan.value = undefined;
    open.value = false;
    tab.schemaDraft = undefined;
    ws.invalidate(tab.id, tab.object);
    message.success("已保存表结构，原定义保留 7 天");
    if (ws.tab === tab) {
      await ws.refresh();
      await nextTick();
      const selected = tab.selectedField ?? "0";
      const row = document.querySelector<HTMLElement>(
        '.designer [data-row="' + selected + '"]',
      );
      if (row) row.scrollIntoView({ block: "nearest" });
      else if (tab.filter) message.info("已保留筛选，改动的字段可能不再匹配");
    }
  } catch (e) {
    problem.value = String(e);
    release();
  } finally {
    password.value = "";
    busy.value = false;
  }
}
defineExpose({ save });
</script>
<template>
  <a-modal
    :open="open"
    :title="'保存表设计 · ' + changes.length + ' 个字段'"
    :width="740"
    :closable="!busy"
    :keyboard="!busy"
    :mask-closable="false"
    :cancel-button-props="{ disabled: busy }"
    :ok-button-props="{ disabled: !plan || !password.trim() || busy }"
    ok-text="验证密码并提交"
    cancel-text="返回修改"
    @cancel="cancel"
    @ok="commit"
    destroy-on-close
  >
    <div class="review">
      <strong
        >{{ names[ws.current.profile.env] }} · {{ ws.current.profile.name }} ·
        {{ targetLabel(ws.current.profile) }} /
        {{ ws.current.profile.database }} / {{ ws.tab?.object }}</strong
      >
      <div class="diff">
        <section v-for="({ edit, changes: details }, i) in changes" :key="i">
          <b>{{ edit.original || "新增字段" }}</b>
          <div v-for="[name, old, next] in details" :key="name" class="change">
            <span>{{ name }}</span><code>{{ mask(old || "—") }}</code
            ><ArrowRight /><code>{{ mask(next || "—") }}</code>
          </div>
        </section>
      </div>
      <span v-if="busy">{{
        plan ? "正在验证并提交，请勿重复操作…" : "正在检查表定义及已有数据…"
      }}</span>
      <template v-if="plan">
        <strong>SQL 预览</strong>
        <pre>{{ mask(plan.sql) }}</pre>
        <span class="muted"
          >提交前加密备份原定义，保留 7 天。{{
            ws.current.profile.kind === "mysql"
              ? "MySQL 将执行一条 ALTER TABLE，可能锁表。"
              : "PostgreSQL 将在事务中执行，可能锁表。"
          }}</span
        >
        <span v-if="changes.some((c) => !c.edit.original)" class="warning"
          >恢复只还原原有字段，新增列不会自动删除。</span
        >
        <span
          v-if="
            changes.some(
              (c) => c.edit.original && c.edit.original !== c.edit.name,
            )
          "
          class="warning"
          >字段改名可能影响依赖它的外部 SQL。</span
        >
        <a-input-password
          v-model:value="password"
          autocomplete="new-password"
          placeholder="当前连接密码"
          :disabled="busy"
          @pressEnter="commit"
        />
      </template>
      <div v-if="problem" class="failure" role="alert">
        {{ problem }}
        <button :disabled="busy" @click="compare">核对服务器定义</button>
        <pre v-if="latest">
原定义 → 服务器当前值
{{ latest }}</pre>
      </div>
    </div>
  </a-modal>
</template>
<style scoped>
.review,
.diff {
  display: flex;
  flex-direction: column;
  gap: var(--gap);
  font-size: var(--font);
  overflow-wrap: anywhere;
}
.review {
  max-height: 65vh;
  overflow: auto;
}
.diff,
pre {
  overflow: auto;
  flex: none;
  max-height: 22vh;
  border: 1px solid var(--line);
  border-radius: var(--radius);
  padding: var(--pad);
}
.change {
  display: grid;
  align-items: center;
  grid-template-columns: 15% 1fr var(--lg) 1fr;
  gap: var(--gap);
  margin-top: var(--sm);
  color: var(--secondary);
}
.change code:last-child {
  color: var(--accent);
}
code,
pre {
  font-family: var(--mono);
  white-space: pre-wrap;
}
pre {
  background: var(--wash);
  margin: 0;
}
.warning {
  color: var(--amber);
}
</style>
