<script setup lang="ts">
import { ref } from "vue";
import { Input as AInput, Modal as AModal } from "ant-design-vue";
import {
  unlocked,
  checkPassword,
  passwordHint,
} from "../../api/project-access";
import { api } from "../../api/client";
import { useOps } from "../../stores/ops";
const hub = useOps();
const name = ref(""),
  password = ref(""),
  again = ref(""),
  pending = ref(false),
  error = ref("");
async function create() {
  const prompt = hub.projectPrompt,
    title = name.value.trim();
  if (!prompt || pending.value || !title) return;
  if (["演示项目", "未分组"].includes(title)) {
    error.value = "该名称已保留，请换一个项目名称";
    return;
  }
  error.value = checkPassword(password.value, again.value);
  if (error.value) return;
  pending.value = true;
  error.value = "";
  try {
    const id = await api<string>("project_save", {
      name: title,
      id: "",
      password: password.value,
    });
    if (!id) throw Error("未取得项目编号，请刷新项目列表");
    if (!hub.hasProject(id)) hub.state.projects.push({ id, name: title });
    unlocked.add(id);
    hub.projectPrompt = undefined;
    prompt.next(id);
  } catch (e) {
    error.value = String(e);
  } finally {
    pending.value = false;
  }
}
</script>
<template>
  <a-modal
    open
    title="新建项目"
    :mask-closable="false"
    :closable="!pending"
    :keyboard="!pending"
    :confirm-loading="pending"
    ok-text="创建项目"
    :ok-button-props="{ disabled: !name.trim() }"
    :cancel-button-props="{ disabled: pending }"
    @ok="create"
    @cancel="!pending && (hub.projectPrompt = undefined)"
  >
    <div class="ops-form">
      <label class="wide"
        >项目名称<a-input
          v-model:value="name"
          aria-label="项目名称"
          :maxlength="64"
          placeholder="例如 电商平台"
          autofocus
          :disabled="pending"
          @pressEnter="create"
      /></label>
      <label class="wide"
        >项目密码<a-input
          v-model:value="password"
          aria-label="项目密码"
          type="password"
          autocomplete="new-password"
          :disabled="pending"
      /></label>
      <label class="wide"
        >确认项目密码<a-input
          v-model:value="again"
          aria-label="确认项目密码"
          type="password"
          autocomplete="new-password"
          :disabled="pending"
          @pressEnter="create"
      /></label>
      <div class="ops-note">{{ passwordHint }}</div>
      <div v-if="error" class="ops-note failure" role="alert">{{ error }}</div>
    </div>
  </a-modal>
</template>
