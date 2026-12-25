<script setup lang="ts">
import * as monaco from "monaco-editor/esm/vs/editor/editor.api.js";
import { ref, onMounted, onBeforeUnmount, watch } from "vue";
import { mask } from "../api/privacy";
const props = defineProps<{ old: string; value: string }>();
const host = ref<HTMLElement>();
let diff: monaco.editor.IStandaloneDiffEditor | undefined;
const original = monaco.editor.createModel(mask(props.old), "plaintext");
const modified = monaco.editor.createModel(mask(props.value), "plaintext");
onMounted(() => {
  diff = monaco.editor.createDiffEditor(host.value!, {
    automaticLayout: true,
    readOnly: true,
    originalEditable: false,
    ignoreTrimWhitespace: false,
    wordWrap: "on",
    links: false,
    scrollBeyondLastLine: false,
    minimap: { enabled: false },
  });
  diff.setModel({ original, modified });
});
watch(
  () => props.value,
  (v) => modified.setValue(mask(v)),
);
onBeforeUnmount(() => {
  diff?.dispose();
  original.dispose();
  modified.dispose();
});
</script>
<template>
  <div ref="host" class="cell-diff" aria-label="原值和新值对比" />
</template>
<style scoped>
.cell-diff {
  min-height: calc(var(--row) * 9);
  border: 1px solid var(--line);
}
</style>
