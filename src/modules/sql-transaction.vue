<script setup lang="ts">
import { ref, watch } from "vue";
import {
  Modal as AModal,
  InputPassword as AInputPassword,
} from "ant-design-vue";
import { useWorkspace } from "../stores/workspace";
import { names } from "../api/client";
import { mask } from "../api/privacy";
const ws = useWorkspace();
const pass = ref("");
watch(
  () => ws.approval,
  () => (pass.value = ""),
);
function cancel() {
  if (ws.approval?.tab.running) return;
  if (ws.approval?.plan) void ws.transaction("discard");
  else ws.approval = undefined;
}
</script>
<template>
  <div class="tx-tools">
    <template v-if="ws.tab?.manual"
      ><button :disabled="!!ws.tab.running" @click="ws.requestCommit">
        提交
      </button>
      <button :disabled="!!ws.tab.running" @click="ws.transaction('rollback')">
        回滚
      </button></template
    >
    <button
      v-else
      :disabled="!!ws.tab?.running"
      title="开启手动事务，同一标签使用同一连接，空闲 10 分钟后回滚"
      @click="ws.transaction('begin')"
    >
      自动提交
    </button>
    <AModal
      :open="!!ws.approval"
      :title="ws.approval?.plan ? '预览 SQL 变更' : '提交当前事务'"
      :ok-text="ws.approval?.plan ? '继续执行' : '继续提交'"
      cancel-text="取消"
      :confirm-loading="!!ws.approval?.tab.running"
      :ok-button-props="{ disabled: !pass }"
      :mask-closable="false"
      @cancel="cancel"
      @ok="ws.transaction(ws.approval?.plan ? 'apply' : 'commit', '', pass)"
    >
      <section v-if="ws.approval" class="tx-review">
        <strong
          >{{ mask(ws.connectionName(ws.approval.tab.id)) }} ·
          {{ mask(ws.current.profile.database) }} ·
          {{ names[ws.current.profile.env] }}</strong
        >
        <span v-if="ws.approval.plan"
          >{{ ws.approval.plan.verb }} · {{ mask(ws.approval.plan.table) }} ·
          {{
            ws.approval.plan.ddl
              ? "结构变更"
              : "预计影响 " + ws.approval.plan.rows + " 行"
          }}</span
        >
        <span
          >{{
            ws.approval.plan && ws.approval.tab.manual
              ? "执行后等待手动提交。取消系统确认或执行失败将回滚整个事务。"
              : "确认后直接提交。"
          }}直接 SQL 不进入回收站，请提前备份。</span
        >
        <a-input-password
          v-model:value="pass"
          autocomplete="off"
          placeholder="输入当前数据库密码"
        />
      </section>
    </AModal>
  </div>
</template>
<style scoped>
.tx-tools {
  display: flex;
  align-items: center;
  color: var(--accent);
}
.tx-review {
  display: grid;
  gap: var(--pad);
  padding-block: var(--pad);
  overflow-wrap: anywhere;
}
</style>
