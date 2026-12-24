<script setup lang="ts">
import { targetLabel } from "../api/client";
import { computed, ref, watch } from "vue";
import {
  Drawer as ADrawer,
  Modal as AModal,
  InputPassword as AInputPassword,
  Empty as AEmpty,
  Button as AButton,
  message,
} from "ant-design-vue";
import { RefreshCw, ShieldCheck, Undo2, Trash2 } from "lucide-vue-next";
import { api, names, desktop } from "../api/client";
import { useWorkspace } from "../stores/workspace";

import { mask } from "../api/privacy";
async function verify(item: Item) {
  busy.value = true;
  try {
    const r = await api<{
      matched: number;
      missing: number;
      different: number;
    }>("transfer_verify", { item: item.id });
    item.check =
      "一致 " +
      r.matched +
      " · 缺失 " +
      r.missing +
      " · 不一致 " +
      r.different +
      "。只核对当前数据，不推断上次提交状态。";
  } catch (e) {
    message.error(String(e));
  } finally {
    busy.value = false;
  }
}
const keyword = ref("");
const labels = {
  transfer: "传输核对",
  redisValue: "Redis 字符串修改",
  design: "新增结构（保存定义，不自动移除）",
  insert: "新增记录（保留提交副本，不自动删行）",
  deleteRows: "删除记录",
  batch: "批量数据修改",
  cell: "数据修改",
  rename: "字段改名",
  schema: "字段定义修改（恢复不删除新增列）",
  comment: "注释修改",
  add: "新增字段",
};
interface Item {
  kind?: keyof typeof labels;
  diff?: string[];
  count?: number;
  check?: string;
  previousFields?: { name: string; type: string }[];
  id: string;
  owner: string;
  label: string;
  pending: boolean;
  created: number;
  expires: number;
}
const ws = useWorkspace(),
  opened = ref(false),
  busy = ref(false),
  loading = ref(false);
const rows = ref<Item[]>([]),
  pass = ref(""),
  problem = ref("");
const choice = ref<{ item: Item; restore: boolean }>();
const profile = computed(() => ws.danger?.connection.profile);
const time = (s: number) =>
  new Date(s * 1000).toLocaleString("zh-CN", { hour12: false });
const source = (id: string) => ws.saved.find((c) => c.id === id)?.profile;
watch(
  () => ws.danger,
  () => {
    pass.value = "";
    problem.value = "";
  },
);
async function refresh() {
  if (!desktop || loading.value) return;
  loading.value = true;
  try {
    rows.value = await api<Item[]>("recycle_items");
  } catch (e) {
    message.error(String(e));
  } finally {
    loading.value = false;
  }
}
function show() {
  opened.value = true;
  void refresh();
}
defineExpose({ show });
async function remove() {
  if (busy.value) return;
  const d = ws.danger;
  if (!d?.key) {
    ws.danger = undefined;
    return;
  }
  if (!pass.value.trim()) return;
  busy.value = true;
  problem.value = "";
  try {
    await api("guarded_delete", {
      id: d.connection.id,
      name: d.key,
      password: pass.value,
    });
    ws.danger = undefined;
    ws.invalidate(d.connection.id);
    message.success("已移入回收站，保留 7 天");
  } catch (e) {
    problem.value = String(e);
  } finally {
    pass.value = "";
    busy.value = false;
  }
}
async function resolve() {
  if (!choice.value || busy.value) return;
  const { item, restore } = choice.value;
  busy.value = true;
  try {
    await api("resolve_copy", { item: item.id, restore });
    if (restore) ws.invalidate(item.owner);
    message.success(restore ? "已恢复到原数据库" : "已永久清除副本");
  } catch (e) {
    message.error(String(e));
  } finally {
    busy.value = false;
    choice.value = undefined;
    await refresh();
  }
}
</script>
<template>
  <a-modal
    :open="!!ws.danger"
    :title="ws.danger?.key ? '确认删除 1 个 Redis 键' : '已拦截危险操作'"
    :mask-closable="false"
    :closable="!busy"
    :keyboard="!busy"
    @cancel="!busy && (ws.danger = undefined)"
    @ok="remove"
    :ok-text="ws.danger?.key ? '验证密码并删除' : '知道了'"
    :ok-button-props="{
      danger: !!ws.danger?.key,
      disabled: !!ws.danger?.key && !pass.trim(),
    }"
    :confirm-loading="busy"
    :cancel-button-props="{ disabled: busy }"
    cancel-text="取消"
    destroy-on-close
  >
    <div v-if="profile" class="bin-body">
      <p>
        {{ profile.name }} · {{ names[profile.env] }}<br />{{
          profile.host
            ? (profile.username || "default") +
              "@" +
              targetLabel(profile) +
              " / "
            : ""
        }}{{ profile.database }}
      </p>
      <template v-if="ws.danger?.key">
        <code>{{ ws.danger.key }}</code>
        <p>
          将删除原键。OpsHub 会先在本机保存并校验加密副本，保留 7
          天。备份或认证失败时停止删除。
        </p>
        <a-input-password
          v-model:value="pass"
          placeholder="请输入当前连接的数据库密码"
          autocomplete="off"
          :disabled="busy"
          @pressEnter="remove"
        />
        <p v-if="problem" class="failure" role="alert">{{ problem }}</p>
      </template>
      <p v-else-if="profile.kind !== 'redis'">
        无法保证这项操作可恢复，已禁止直接运行。请使用对应的表编辑与预览功能。
      </p>
      <p v-else>
        无法保证这项操作可恢复，已禁止执行。当前仅支持使用密码认证的 Redis 7+
        默认用户单键删除，不支持通配符、批量删除和 DROP。
      </p>
    </div>
  </a-modal>
  <a-drawer title="回收站" :open="opened" @close="opened = false" width="470">
    <template #extra
      ><button title="刷新回收站" @click="refresh" :disabled="loading">
        <RefreshCw /></button
    ></template>
    <div class="security"><ShieldCheck />本机加密保存 7 天，到期自动清除</div>
    <p class="muted">
      恢复时核对原行或字段定义。Redis
      保留剩余有效期，不覆盖同名键。退出期间到期的副本将在下次启动时清除。
    </p>
    <a-empty v-if="!rows.length && !loading" description="回收站为空" />
    <input
      type="search"
      v-model="keyword"
      placeholder="查找连接、表名或日期"
      class="bin-search"
    />
    <article
      v-for="item in rows.filter((r) =>
        [source(r.owner)?.name, r.label, time(r.created)]
          .join(' ')
          .toLowerCase()
          .includes(keyword.toLowerCase()),
      )"
      :key="item.id"
      class="bin-body bin-item"
    >
      <strong
        >{{ item.kind ? labels[item.kind] : "Redis 键" }} ·
        {{ mask(item.label) }}</strong
      >
      <template v-if="item.kind === 'transfer'"
        ><span>预检 {{ item.count }} 行 · 不自动删除或重放</span
        ><a-button :loading="busy" @click="verify(item)"
          >按主键核对目标表</a-button
        >{{ item.check }}</template
      >
      <span v-if="item.kind === 'design' && item.diff?.length"
        >组成字段 {{ mask(item.diff.join(" → ")) }}</span
      >
      <span v-if="item.kind === 'design' && !item.previousFields?.length"
        >创建前无此表</span
      >
      <details v-if="item.previousFields?.length">
        <summary>原字段定义 · 不自动移除</summary>
        <div v-for="f in item.previousFields" :key="f.name">
          {{ mask(f.name) }} · {{ mask(f.type) }}
        </div>
      </details>
      <span
        >{{ source(item.owner)?.name }} · DB
        {{ source(item.owner)?.database }}</span
      >
      <span v-if="item.pending" class="failure"
        >操作结果待核实，请先检查原数据库。</span
      >
      <span class="muted"
        >{{ time(item.created) }} 存入<br />{{ time(item.expires) }} 到期</span
      >
      <div class="actions">
        <a-button
          v-if="
            item.kind !== 'add' &&
            item.kind !== 'transfer' &&
            item.kind !== 'design' &&
            item.kind !== 'insert'
          "
          @click="choice = { item, restore: true }"
          ><Undo2 />恢复</a-button
        >
        <a-button danger @click="choice = { item, restore: false }"
          ><Trash2 />永久清除</a-button
        >
      </div>
    </article>
  </a-drawer>
  <a-modal
    :open="!!choice"
    :title="choice?.restore ? '恢复到原数据库？' : '永久清除副本？'"
    :ok-text="choice?.restore ? '确认恢复' : '确认永久清除'"
    cancel-text="取消"
    :ok-button-props="{ danger: !choice?.restore }"
    :confirm-loading="busy"
    :cancel-button-props="{ disabled: busy }"
    :closable="!busy"
    :mask-closable="false"
    @cancel="!busy && (choice = undefined)"
    @ok="resolve"
  >
    <div v-if="choice" class="bin-body">
      <code>{{ mask(choice.item.label) }}</code>
      <span>{{ time(choice.item.expires) }} 到期</span>
      <template v-if="choice.restore && choice.item.diff?.length"
        ><strong>提交值 → 恢复值</strong>
        <div style="max-height: 30vh; overflow: auto; overflow-wrap: anywhere">
          <div v-for="(line, i) in choice.item.diff" :key="i">
            {{ mask(line) }}
          </div>
        </div></template
      >
      <span
        >{{ source(choice.item.owner)?.name }} · DB
        {{ source(choice.item.owner)?.database }}</span
      >
      <p>
        {{
          choice.restore
            ? choice.item.kind === "deleteRows"
              ? "只恢复到原表。若主键已存在或结构发生变化，整批停止，不覆盖现有数据。"
              : choice.item.kind
                ? "将在核对当前记录或字段定义后恢复。成功后清除本机副本。"
                : "仅在原键不存在时恢复，成功后清除本机副本。"
            : "只清除本机副本，不影响数据库。此操作无法撤销。"
        }}
      </p>
    </div>
  </a-modal>
</template>
<style scoped>
.bin-search {
  width: 100%;
  background: var(--wash);
  color: var(--ink);
  border: 1px solid var(--line);
  padding: var(--gap);
  border-radius: var(--radius);
}
.bin-body {
  display: grid;
  gap: var(--pad);
  overflow-wrap: anywhere;
  padding: var(--pad) 0;
}
.bin-body p {
  margin: 0;
}
.bin-body code {
  padding: var(--pad);
  background: var(--wash);
  color: var(--ink);
  border-radius: var(--radius);
  white-space: pre-wrap;
}
.bin-item {
  border-top: 1px solid var(--line);
  padding: var(--xl) 0;
  gap: var(--gap);
}
.bin-item button {
  display: flex;
  align-items: center;
  gap: var(--gap);
}
</style>
