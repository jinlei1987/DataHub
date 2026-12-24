<script setup lang="ts">
import { ref } from "vue";
import {
  Modal as AModal,
  InputPassword as AInputPassword,
  message,
} from "ant-design-vue";
import { api } from "../api/client";
import { mask } from "../api/privacy";
import { useWorkspace } from "../stores/workspace";
interface Detail {
  page?: { rows: string[]; next: string };
  kind: string;
  size: number;
  expires: number;
  ttl: number;
  value: string | null;
}
const ws = useWorkspace(),
  detail = ref<Detail>(),
  name = ref(""),
  draft = ref(""),
  mode = ref("keep"),
  seconds = ref(3600),
  password = ref(""),
  busy = ref(false),
  review = ref(false),
  problem = ref("");
function close() {
  if (busy.value) return;
  password.value = "";
  problem.value = "";
  if (review.value) {
    review.value = false;
    return;
  }
  detail.value = undefined;
  draft.value = "";
}
async function show(key: string, cursor = "0") {
  const origin = ws.tab;
  if (busy.value || !origin) return;
  busy.value = true;
  try {
    const data = await api<Detail>("redis_detail", {
      id: origin.id,
      name: key,
      cursor,
    });
    if (ws.tab !== origin) return;
    if (data.value !== null && mask(data.value) !== data.value)
      data.value = null;
    name.value = key;
    detail.value = data;
    draft.value = data.value ?? "";
    mode.value = "keep";
    review.value = false;
  } catch (e) {
    message.error(String(e));
  } finally {
    busy.value = false;
  }
}
async function submit() {
  const d = detail.value;
  if (!d || busy.value) return;
  if (d.value === null) {
    close();
    return;
  }
  if (!review.value) {
    review.value = true;
    return;
  }
  busy.value = true;
  problem.value = "";
  try {
    await api("redis_update", {
      id: ws.current.id,
      password: password.value,
      change: {
        name: name.value,
        before: d.value,
        after: draft.value,
        expires: d.expires,
        seconds:
          mode.value === "keep"
            ? 0
            : mode.value === "persist"
              ? -1
              : seconds.value,
      },
    });
    detail.value = undefined;
    draft.value = "";
    message.success("已更新，原值保留 7 天");
    ws.invalidate(ws.current.id);
  } catch (e) {
    problem.value = String(e);
  } finally {
    password.value = "";
    busy.value = false;
  }
}
defineExpose({ show });
</script>
<template>
  <a-modal
    :open="!!detail"
    title="Redis 键详情 · 单机"
    :closable="!busy"
    :keyboard="!busy"
    :mask-closable="false"
    @cancel="close"
    @ok="submit"
    :confirm-loading="busy"
    :ok-text="
      detail?.value === null ? '完成' : review ? '验证密码并更新' : '预览修改'
    "
    :ok-button-props="{
      disabled: review
        ? !password
        : mode === 'change' && (!Number.isSafeInteger(seconds) || seconds < 1),
    }"
    :cancel-text="review ? '返回' : '取消'"
  >
    <template v-if="detail"
      ><b
        >{{ ws.current.profile.name }} / DB {{ ws.current.profile.database }} /
        {{ mask(name) }}</b
      >
      <p>
        {{ detail.kind }} · {{ detail.size }} 字节 ·
        {{ detail.ttl === -1 ? "永久" : "读取时剩余 " + detail.ttl + " ms" }}
      </p>
      <template v-if="detail.page">
        <pre>{{ detail.page.rows.join("\n") }}</pre>
        <button @click="show(name)">首页</button
        ><button
          v-if="detail.page.next !== '0'"
          @click="show(name, detail.page.next)"
        >
          下一批
        </button></template
      >
      <p v-else-if="detail.value === null">
        仅支持查看和编辑 64 KiB 内的非敏感 UTF-8
        字符串。大型键、二进制和受保护内容仅展示元数据。暂不支持集群。
      </p>
      <template v-else-if="!review">
        <textarea aria-label="Redis 字符串" v-model="draft" rows="7" />
        <select v-model="mode">
          <option value="keep">保留原 TTL</option>
          <option value="change">重新设置 TTL（秒）</option>
          <option value="persist">永久保存</option>
        </select>
        <input
          type="number"
          min="1"
          v-if="mode === 'change'"
          v-model.number="seconds"
      /></template>
      <template v-else>
        <pre
          >{{ mask(JSON.stringify(detail.value)) }} → {{
            mask(JSON.stringify(draft))
          }}</pre>
        <p>
          {{
            mode === "keep"
              ? "保留原到期时间"
              : mode === "change"
                ? seconds + " 秒后过期"
                : "永久保存"
          }}。提交前加密备份，原到期时间已过或键发生变化时无法恢复。
        </p>
        <a-input-password
          v-model:value="password"
          autocomplete="new-password"
          placeholder="当前连接密码"
      /></template>
      <p v-if="problem" class="failure">{{ problem }}</p></template
    >
  </a-modal>
</template>
<style scoped>
textarea,
select,
input,
pre {
  color: var(--ink);
  background: var(--wash);
  border: 1px solid var(--line);
  border-radius: var(--radius);
  padding: var(--gap);
  margin-bottom: var(--gap);
}
textarea,
pre {
  width: 100%;
  white-space: pre-wrap;
  overflow: auto;
  max-height: 40vh;
  overflow-wrap: anywhere;
}
</style>
