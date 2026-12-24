<script setup lang="ts">
import { nextTick, ref } from "vue";
import { Bot, Send, Plug, Zap, MessageSquarePlus } from "lucide-vue-next";
import { api } from "../../api/client";
import { mask } from "../../api/privacy";
import type { Asset } from "../../stores/ops";
const props = defineProps<{ asset: Asset }>();
const models = ref<string[]>([]),
  model = ref(props.asset.model),
  text = ref(""),
  busy = ref(false),
  error = ref(""),
  test = ref("");
const lines = ref<{ role: string; content: string }[]>([]),
  scroll = ref<HTMLElement>();
const listId = "models-" + props.asset.id;
async function request(send: boolean) {
  if (busy.value) return;
  const choice = model.value.trim();
  if (send && (!choice || !text.value.trim())) return;
  busy.value = true;
  error.value = "";
  const messages = send
    ? [...lines.value.slice(-30), { role: "user", content: text.value.trim() }]
    : [];
  try {
    const data = await api<{ models: string[]; reply: string }>(
      "model_request",
      { id: props.asset.id, model: choice, messages },
    );
    if (!send) {
      models.value = data.models;
      if (!choice) model.value = data.models[0] || "";
      test.value = "接口可用 · " + data.models.length + " 个模型";
    } else {
      lines.value = [
        ...lines.value,
        messages[messages.length - 1],
        { role: "assistant", content: data.reply },
      ];
      text.value = "";
      await nextTick();
      scroll.value?.scrollTo(0, scroll.value.scrollHeight);
    }
  } catch (e) {
    error.value = String(e);
    test.value = "";
  } finally {
    busy.value = false;
  }
}
function reset() {
  lines.value = [];
  text.value = "";
  error.value = "";
}
</script>
<template>
  <div class="op-line op-head">
    <Bot /><b>{{ asset.provider === "openai" ? "OpenAI 兼容" : "Ollama" }}</b>
    <input
      class="op-text"
      v-model="model"
      :list="listId"
      aria-label="对话模型"
      placeholder="输入或选择模型"
      :disabled="busy || !!lines.length"
    />
    <datalist :id="listId">
      <option v-for="m in models" :key="m" :value="m" />
    </datalist>
    <button class="op-stroke" :disabled="busy" @click="request(false)">
      <Plug />测试连接
    </button>
    <div class="spacer" />
    <button :disabled="busy || !lines.length" @click="reset">
      <MessageSquarePlus />新对话
    </button>
  </div>
  <div class="chat-feed" ref="scroll">
    <div v-if="!lines.length" class="ops-empty">
      <Bot />
      <h2>{{ mask(asset.name) }}</h2>
      <p>{{ mask(asset.endpoint) }}</p>
      <p>仅发送你在此处提交的对话，不会读取终端、日志或数据库。</p>
      <p v-if="models.length">选择模型或输入名称开始对话</p>
    </div>
    <div
      v-for="(line, i) in lines"
      :key="i"
      class="chat-line"
      :class="line.role"
    >
      <b>{{ line.role === "user" ? "你" : mask(model) }}</b>
      <div>{{ mask(line.content) }}</div>
    </div>
  </div>
  <div class="composer">
    <div v-if="error" role="alert" class="failure">{{ error }}</div>
    <div v-if="test" class="op-ok">{{ test }}</div>
    <textarea
      v-model="text"
      :disabled="busy"
      aria-label="对话内容"
      placeholder="输入问题，请先移除密码和业务敏感信息"
      @keydown.enter.exact.prevent="!$event.isComposing && request(true)"
    />
    <div class="op-line">
      <Zap /><small>最近 15 轮上下文 · Shift + Enter 换行</small>
      <div class="spacer" />
      <button
        class="play"
        :disabled="busy || !text.trim() || !model.trim()"
        @click="request(true)"
      >
        <Send />{{ busy ? "请求中…" : "发送" }}
      </button>
    </div>
  </div>
</template>
