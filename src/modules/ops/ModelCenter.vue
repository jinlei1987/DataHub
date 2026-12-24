<script setup lang="ts">
import { computed, ref } from "vue";
import {
  Bot,
  Pencil,
  Plus,
  Search,
  MessageSquare,
  Cpu,
  Cloud,
} from "lucide-vue-next";
import { names } from "../../api/client";
import { mask } from "../../api/privacy";
import { useOps } from "../../stores/ops";

const hub = useOps();
const search = ref("");
const models = computed(() => {
  const term = search.value.trim().toLowerCase();
  return hub.models.filter((a) =>
    mask([hub.caption(a), hub.describe(a)].join(" "))
      .toLowerCase()
      .includes(term),
  );
});
</script>
<template>
  <div class="ops-board model-center">
    <div class="ops-wrap">
      <header class="op-line board-title">
        <h1 class="op-grow">模型服务</h1>
        <button class="primary" @click="hub.edit('model')">
          <Plus />添加模型 API
        </button>
      </header>
      <div v-if="hub.models.length" class="op-line model-filter">
        <label class="search">
          <Search /><input
            v-model="search"
            type="search"
            aria-label="搜索模型服务"
            placeholder="搜索名称、接口类型或项目"
          />
        </label>
        <small>共 {{ models.length }} 个服务</small>
      </div>
      <section v-if="models.length" class="op-group model-list">
        <header class="model-grid">
          <span>服务名称</span><span>接口类型</span><span>所属项目</span
          ><span>操作</span>
        </header>
        <div v-for="a in models" :key="a.id" class="model-grid model-row">
          <button
            class="model-name"
            @click="hub.open(a)"
            :title="mask(hub.caption(a))"
          >
            <component
              :is="a.provider === 'ollama' ? Cpu : Cloud"
              :class="{ ollama: a.provider === 'ollama' }"
            />
            <span
              ><b>{{ mask(a.name) }}</b
              ><small>{{ mask(a.model || a.endpoint) }}</small></span
            >
          </button>
          <span>{{ a.provider === "ollama" ? "Ollama" : "OpenAI 兼容" }}</span>
          <span :title="mask(hub.caption(a))"
            >{{ mask(hub.modelProjectName(a.project))
            }}<small>{{ names[a.env] }}</small></span
          >
          <div class="op-line">
            <button title="编辑模型服务" @click="hub.edit('model', a)">
              <Pencil />
            </button>
            <button class="op-stroke" @click="hub.open(a)">
              <MessageSquare />对话
            </button>
          </div>
        </div>
      </section>
      <div v-else class="ops-empty">
        <Bot />
        <h3>{{ search ? "没有匹配的服务" : "添加第一个模型服务" }}</h3>
        <button v-if="search" class="op-stroke" @click="search = ''">
          清除搜索
        </button>
        <p v-else>
          支持 OpenAI 兼容接口和 Ollama。只有你手动发送的对话会交给模型。
        </p>
      </div>
    </div>
  </div>
</template>
