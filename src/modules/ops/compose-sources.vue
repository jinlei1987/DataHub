<script setup lang="ts">
import { scrub } from "./docker-client";

defineProps<{ paths: string; environment?: boolean }>();
</script>

<template>
  <ol
    class="compose-files"
    :aria-label="environment ? '环境文件加载顺序' : '配置合并顺序'"
    tabindex="0"
  >
    <li v-for="(file, index) in paths.split(',')" :key="index">
      <span>{{
        environment
          ? "环境 " + (index + 1)
          : index === 0
            ? "基础配置"
            : "覆盖 " + index
      }}</span>
      <code>{{ scrub(file) }}</code>
    </li>
  </ol>
</template>

<style scoped>
.compose-files {
  display: grid;
  gap: var(--sm);
  padding: 0;
  margin: 0;
  max-height: calc(3 * var(--row));
  overflow: auto;
  font-size: var(--small);
  list-style: none;
}
li {
  display: flex;
  gap: var(--gap);
  align-items: baseline;
}
span {
  flex: none;
  width: calc(4em + var(--pad));
  text-align: center;
  background: var(--tint);
  border-radius: var(--sm);
  color: var(--accent);
}
li:first-child span {
  background: var(--grid);
  color: var(--text);
}
code {
  font-family: var(--mono);
  color: var(--text);
  overflow-wrap: anywhere;
  min-width: 0;
  white-space: pre-wrap;
}
</style>
