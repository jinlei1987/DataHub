<script setup lang="ts">
import { ref } from "vue";
import { message, Checkbox as ACheckbox } from "ant-design-vue";
import { api } from "../api/client";
import { mask } from "../api/privacy";
import { useWorkspace } from "../stores/workspace";
import { useOps } from "../stores/ops";
const hub = useOps(),
  ws = useWorkspace(),
  include = ref(false),
  busy = ref(false);
const emit = defineEmits<{ close: [] }>();
const safe = (s: string) =>
  mask(s) === s &&
  !/password|passwd|passphrase|token|secret|credential|api[_-]?key|auth\s|密钥|密码/i.test(
    s,
  );
async function archive(save: boolean) {
  if (busy.value) return;
  busy.value = true;
  try {
    const project = hub.project;
    const drafts = ws.tabs
      .filter((t) => t.view === "query" && hub.owner(t.id) === project)
      .map((t) => ({ id: t.id, name: t.name, text: t.text }));
    const logs = include.value
      ? ws.history.filter((h) => hub.owner(h.id) === project)
      : [];
    if (
      save &&
      (drafts.some((d) => !safe(d.name) || !safe(d.text)) ||
        logs.some((h) => !safe(h.text)))
    )
      throw Error("含疑似敏感信息，请先移除相关内容或取消包含历史");
    const data = await api<string | null>("query_archive", {
      project,
      content: save ? JSON.stringify({ drafts, logs }) : null,
    });
    if (data === null) return;
    if (save) {
      message.success(
        "已加密保存 " + drafts.length + " 个查询和 " + logs.length + " 条历史",
      );
      return;
    }
    const input = JSON.parse(data) as {
      drafts: typeof drafts;
      logs: typeof logs;
    };
    const exists = (id: string) =>
      hub.owner(id) === project && !!ws.rememberScope(id);
    const valid = input.drafts.filter((d) => exists(d.id));
    valid.forEach((d) => ws.create(d.id, d.name, d.text));
    ws.history = [
      ...input.logs.filter((h) => exists(h.id)),
      ...ws.history,
    ].slice(0, 50);
    message.info(
      "恢复 " +
        valid.length +
        " 个查询，跳过已移除连接 " +
        (input.drafts.length - valid.length) +
        " 个。请核对连接后运行",
    );
    emit("close");
  } catch (e) {
    message.error(String(e));
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <details>
    <summary>加密保存与恢复查询</summary>
    <p>
      仅存档当前项目的查询，使用项目密钥加密。恢复时不连接、不执行。表设计及数据草稿请另行处理。
    </p>
    <a-checkbox v-model:checked="include">同时保存会话历史</a-checkbox>
    <div>
      <button :disabled="busy" @click="archive(true)">保存查询存档</button
      ><button :disabled="busy" @click="archive(false)">打开存档</button>
    </div>
  </details>
</template>
<style scoped>
details {
  margin-bottom: var(--pad);
}
summary,
button {
  cursor: pointer;
  color: var(--accent);
}
button {
  margin: var(--gap);
}
</style>
