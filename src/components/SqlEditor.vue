<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref, watch } from "vue";
import * as monaco from "monaco-editor/esm/vs/editor/editor.api.js";
import "monaco-editor/esm/vs/basic-languages/sql/sql.contribution";
import "monaco-editor/esm/vs/editor/contrib/suggest/browser/suggestController.js";
import "monaco-editor/esm/vs/editor/contrib/find/browser/findController.js";
import "monaco-editor/esm/vs/editor/contrib/bracketMatching/browser/bracketMatching.js";
import EditorWorker from "monaco-editor/esm/vs/editor/editor.worker?worker";
import { useWorkspace } from "../stores/workspace";
import { typeOf } from "../api/client";
import { message } from "ant-design-vue";
const ws = useWorkspace(),
  host = ref<HTMLDivElement>();
let editor: monaco.editor.IStandaloneCodeEditor;
const providers: monaco.IDisposable[] = [];
const models = new Map<string, monaco.editor.ITextModel>();
const cursor = ref({ lineNumber: 1, column: 1 });
function selectModel() {
  if (!ws.tab) return;
  const lang = ["redis", "mongo"].includes(typeOf(ws.current))
    ? "plaintext"
    : "sql";
  if (!models.has(ws.active))
    models.set(ws.active, monaco.editor.createModel(ws.tab.text, lang));
  editor.setModel(models.get(ws.active)!);
}
function selection() {
  const sel = editor?.getSelection();
  return sel ? editor.getModel()?.getValueInRange(sel) : "";
}
async function formatQuery() {
  try {
    const key = ws.active;
    const { format } = await import("sql-formatter");
    if (key !== ws.active || !ws.tab) return;
    const type = typeOf(ws.current);
    const formatted = format(editor.getValue(), {
      language:
        type === "mysql" ? "mysql" : type === "postgres" ? "postgresql" : "sql",
      keywordCase: "upper",
      tabWidth: 4,
    });
    editor.executeEdits("format", [
      { range: editor.getModel()!.getFullModelRange(), text: formatted },
    ]);
  } catch {
    message.warning("当前语句无法格式化，请检查方言和语法");
  }
}
onMounted(() => {
  (
    self as typeof self & { MonacoEnvironment: monaco.Environment }
  ).MonacoEnvironment = { getWorker: () => new EditorWorker() };
  monaco.editor.defineTheme("hub", {
    base: "vs",
    inherit: true,
    rules: [
      { token: "keyword", foreground: "3854CB", fontStyle: "bold" },
      { token: "string", foreground: "098665" },
      { token: "number", foreground: "AE5A24" },
      { token: "identifier", foreground: "24344B" },
    ],
    colors: {
      "editor.lineHighlightBackground": "#f5f8ff",
      "editorLineNumber.foreground": "#9aa7ba",
      "editorLineNumber.activeForeground": "#4259ae",
      "editor.selectionBackground": "#d9e5ff",
    },
  });
  editor = monaco.editor.create(host.value!, {
    model: null,
    automaticLayout: true,
    theme: ws.dark ? "vs-dark" : "hub",
    fontSize: 14,
    fontFamily: '"SF Mono",Menlo,monospace',
    lineHeight: 25,
    minimap: { enabled: false },
    lineNumbersMinChars: 3,
    glyphMargin: false,
    scrollBeyondLastLine: false,
    padding: { top: 15, bottom: 10 },
    overviewRulerLanes: 0,
    renderLineHighlight: "all",
    folding: false,
    occurrencesHighlight: "off",
    wordWrap: "on",
    scrollbar: { verticalScrollbarSize: 8 },
    fixedOverflowWidgets: true,
  });
  selectModel();
  editor.onDidChangeModelContent(() => {
    if (ws.tab && models.get(ws.active) === editor.getModel())
      ws.tab.text = editor.getValue();
  });
  editor.onDidChangeCursorPosition((e) => (cursor.value = e.position));
  editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter, () =>
    ws.run(selection()),
  );
  providers.push(
    monaco.languages.registerCompletionItemProvider("sql", {
      provideCompletionItems(model, pos) {
        if (!ws.tab) return { suggestions: [] };
        const w = model.getWordUntilPosition(pos);
        const range = new monaco.Range(
          pos.lineNumber,
          w.startColumn,
          pos.lineNumber,
          w.endColumn,
        );
        const words = [
          "SELECT",
          "FROM",
          "WHERE",
          "ORDER BY",
          "GROUP BY",
          "LIMIT",
          "COUNT",
          "LEFT JOIN",
          "DISTINCT",
          ...(ws.catalogs[ws.tab.id]?.objects ?? []),
          ...(ws.tab.result?.columns ?? []),
        ];
        return {
          suggestions: words.map((label) => ({
            label,
            insertText: label,
            range,
            kind: monaco.languages.CompletionItemKind.Text,
          })),
        };
      },
    }),
  );
});
watch(
  () => ws.active,
  () => {
    if (editor) {
      selectModel();
      editor.focus();
    }
  },
);
watch(
  () => ws.tabs.length,
  () => {
    for (const [id, model] of models)
      if (!ws.tabs.some((t) => t.key === id)) {
        model.dispose();
        models.delete(id);
      }
  },
  { flush: "post" },
);
watch(
  () => ws.dark,
  (d) => monaco.editor.setTheme(d ? "vs-dark" : "hub"),
);
onBeforeUnmount(() => {
  editor?.dispose();
  models.forEach((m) => m.dispose());
  providers.forEach((p) => p.dispose());
});
defineExpose({ selection, formatQuery, cursor });
</script>
<template><div ref="host" class="editor"></div></template>
