<script setup lang="ts">
import { ref, watch } from "vue";
import {
  Modal as AModal,
  Input as AInput,
  Checkbox as ACheckbox,
  message,
} from "ant-design-vue";
import {
  promptAccess as request,
  checkPassword,
  passwordHint,
} from "../../api/project-access";
import { api } from "../../api/client";
import { mask } from "../../api/privacy";
import { useOps } from "../../stores/ops";
const hub = useOps(),
  password = ref(""),
  again = ref(""),
  migrate = ref(false),
  busy = ref(false),
  error = ref("");
watch(request, (r) => {
  password.value = again.value = error.value = "";
  migrate.value = !!r?.importing;
});
function finish(ok: boolean) {
  const r = request.value;
  request.value = undefined;
  r?.done(ok);
}
async function submit() {
  const r = request.value;
  if (!r || busy.value || !password.value) return;
  error.value = r.setup ? checkPassword(password.value, again.value) : "";
  if (error.value) return;
  busy.value = true;
  try {
    const count = await api<number>("project_access", {
      project: r.project,
      password: password.value,
      setup: r.setup,
      migrate: migrate.value,
    });
    if (migrate.value)
      message.success(
        "已导入并校验 " + count + " 项，旧凭据保留。未找到的凭据需重新输入。",
      );
    finish(true);
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <a-modal
    v-if="request"
    open
    :z-index="3000"
    :mask-closable="false"
    :keyboard="!busy"
    :closable="!busy"
    :title="
      (request.setup
        ? '设置项目密码'
        : request.importing
          ? '导入旧凭据'
          : '解锁项目') +
      ' · ' +
      mask(hub.projectName(request.project))
    "
    :ok-text="
      request.setup ? '设置并解锁' : request.importing ? '确认导入' : '解锁'
    "
    :confirm-loading="busy"
    :ok-button-props="{ disabled: !password }"
    :cancel-button-props="{ disabled: busy }"
    @ok="submit"
    @cancel="!busy && finish(false)"
  >
    <div class="ops-form">
      <label class="wide"
        >项目密码<a-input
          v-model:value="password"
          type="password"
          aria-label="项目密码"
          :autocomplete="request.setup ? 'new-password' : 'current-password'"
          autofocus
          :disabled="busy"
          @pressEnter="submit"
      /></label>
      <label v-if="request.setup" class="wide"
        >确认项目密码<a-input
          v-model:value="again"
          type="password"
          aria-label="确认项目密码"
          autocomplete="new-password"
          :disabled="busy"
          @pressEnter="submit"
      /></label>
      <div class="ops-note">
        {{
          request.setup
            ? passwordHint
            : "解锁后可在本次使用中切换标签和重连，手动锁定或退出后失效。"
        }}
      </div>
      <a-checkbox
        v-if="request.setup || request.importing"
        v-model:checked="migrate"
        class="wide"
        :disabled="busy || request.importing"
        >导入本项目旧系统凭据和旧副本密钥（可能弹出系统授权，保留原件）</a-checkbox
      >
      <div v-if="error" class="ops-note failure" role="alert">{{ error }}</div>
    </div>
  </a-modal>
</template>
