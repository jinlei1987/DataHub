<script setup lang="ts">
defineProps<{ value: unknown; label: string; depth: number }>();
</script>
<template>
  <details v-if="value !== null && typeof value === 'object'" :open="depth < 1">
    <summary>
      {{ label }} · {{ Array.isArray(value) ? "数组" : "对象" }} ({{
        Object.keys(value).length
      }})
    </summary>
    <JsonTree
      v-for="(v, k) in value"
      :key="k"
      :label="String(k)"
      :value="v"
      :depth="depth + 1"
    />
  </details>
  <div v-else>{{ label }} · {{ JSON.stringify(value) }}</div>
</template>
<style scoped>
details,
div {
  margin-left: var(--pad);
}
summary {
  cursor: pointer;
  color: var(--accent);
}
</style>
