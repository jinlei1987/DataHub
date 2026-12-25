<script setup lang="ts">
import { ref } from "vue";
import { Modal as AModal } from "ant-design-vue";
import { api } from "../../api/client";
import { mask, isSensitiveName } from "../../api/privacy";
const props = defineProps<{ session: string; unit?: string; pid?: string }>();
const open = ref(false),
  busy = ref(false),
  title = ref(""),
  text = ref("");
async function show() {
  if (busy.value) return;
  open.value = busy.value = true;
  text.value = "";
  title.value = props.unit || "PID " + props.pid;
  try {
    let unit = props.unit;
    if (!unit) {
      const info = await api<{ name: string; service: string }>("ssh_host", {
        session: props.session,
        action: "processUnit",
        unit: props.pid,
      });
      title.value += " · " + mask(info.name);
      unit = info.service;
      if (!unit) throw Error("未找到该进程所属的 systemd 服务");
      title.value += " · " + unit;
    }
    const data = await api<{ output: string; truncated: boolean }>("ssh_host", {
      session: props.session,
      action: "journal",
      unit,
    });
    text.value =
      data.output
        .split("\n")
        .map((s) =>
          isSensitiveName(s) ||
          /authorization|bearer\s|-----BEGIN |:\/\/[^/\s]+@/i.test(s)
            ? "[敏感行已隐藏]"
            : mask(s),
        )
        .join("\n") + (data.truncated ? "\n已截断" : "");
  } catch (e) {
    text.value = mask(String(e));
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <button @click="show">{{ unit ? "日志" : "进程与服务日志" }}</button>
  <a-modal v-model:open="open" :title="mask(title)" :footer="null" width="75vw"
    ><p>systemd · 最近 200 行</p>
    <pre>{{ busy ? "读取中…" : text }}</pre>
  </a-modal>
</template>
<style scoped>
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 56vh;
  overflow: auto;
}
</style>
