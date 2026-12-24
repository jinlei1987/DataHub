<script lang="ts">
const models = new Map<string, import("monaco-editor").editor.ITextModel>();
const positions = new Map<
  string,
  import("monaco-editor").editor.ICodeEditorViewState
>();
export function releaseModels(keys: string[]) {
  for (const [id, m] of models)
    if (!keys.includes(id)) {
      m.dispose();
      models.delete(id);
      positions.delete(id);
    }
}
</script>
<script setup lang="ts">
import { atCursor } from "../api/sql";
import { onMounted, onBeforeUnmount, ref, watch } from "vue";
import * as monaco from "monaco-editor/esm/vs/editor/editor.api.js";
import "monaco-editor/esm/vs/basic-languages/sql/sql.contribution";
import "monaco-editor/esm/vs/editor/contrib/suggest/browser/suggestController.js";
import "monaco-editor/esm/vs/editor/contrib/find/browser/findController.js";
import "monaco-editor/esm/vs/editor/contrib/bracketMatching/browser/bracketMatching.js";
import EditorWorker from "monaco-editor/esm/vs/editor/editor.worker?worker";
import { useWorkspace } from "../stores/workspace";
import { api, type Result, typeOf } from "../api/client";
import { message } from "ant-design-vue";
const ws = useWorkspace(),
  host = ref<HTMLDivElement>();
let editor: monaco.editor.IStandaloneCodeEditor;
const providers: monaco.IDisposable[] = [];
let previous = "";
function retain() {
  const state = editor.saveViewState();
  if (previous && state && models.has(previous)) positions.set(previous, state);
}
function currentStatement() {
  const model = editor.getModel(),
    pos = editor.getPosition();
  if (model && pos) {
    const sql = atCursor(model.getValue(), model.getOffsetAt(pos));
    if (sql) void ws.run(sql);
    else message.info("光标处没有语句");
  }
}
const cursor = ref({ lineNumber: 1, column: 1 });
function selectModel() {
  if (!ws.tab || ws.tab.view !== "query") return;
  retain();
  const lang = ["redis", "mongo"].includes(typeOf(ws.current))
    ? "plaintext"
    : "sql";
  if (!models.has(ws.active))
    models.set(ws.active, monaco.editor.createModel(ws.tab.text, lang));
  editor.setModel(models.get(ws.active)!);
  previous = ws.active;
  const view = positions.get(previous);
  if (view) editor.restoreViewState(view);
  cursor.value = editor.getPosition() ?? { lineNumber: 1, column: 1 };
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
    const range = editor.getSelection();
    const formatted = format(selection() || editor.getValue(), {
      language:
        type === "mysql" ? "mysql" : type === "postgres" ? "postgresql" : "sql",
      keywordCase: "upper",
      tabWidth: 4,
    });
    editor.executeEdits("format", [
      {
        range:
          range && !range.isEmpty()
            ? range
            : editor.getModel()!.getFullModelRange(),
        text: formatted,
      },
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
      triggerCharacters: ["."],
      async provideCompletionItems(model, pos) {
        if (!ws.tab) return { suggestions: [] };
        const w = model.getWordUntilPosition(pos);
        const range = new monaco.Range(
          pos.lineNumber,
          w.startColumn,
          pos.lineNumber,
          w.endColumn,
        );
        const id = ws.tab.id,
          catalog = ws.catalogs[id];
        const alias = model
          .getLineContent(pos.lineNumber)
          .slice(0, w.startColumn - 1)
          .match(/([\w$]+)\.$/)?.[1];
        if (alias && catalog?.paging) {
          const from = Array.from(
            model
              .getValue()
              .matchAll(
                /\b(?:from|join)\s+([`"\w$.]+)(?:\s+(?:as\s+)?([\w$]+))?/gi,
              ),
          );
          const name =
            from
              .find((m) => m[2]?.toLowerCase() === alias.toLowerCase())?.[1]
              ?.replace(/[`"]/g, "") || alias;
          const matches = catalog.objects.filter(
            (x) => x === name || x.endsWith("." + name),
          );
          if (matches.length === 1) {
            try {
              const data = await api<Result>("execute", {
                id,
                action: "describe",
                text: matches[0],
                requestId: crypto.randomUUID(),
              });
              if (ws.tab?.id !== id || editor.getModel() !== model)
                return { suggestions: [] };
              return {
                suggestions: (data.fields || []).map((f) => ({
                  label: f.name,
                  insertText: f.name,
                  range,
                  detail: [f.type, f.comment].filter(Boolean).join(" · "),
                  kind: monaco.languages.CompletionItemKind.Field,
                })),
              };
            } catch {
              return { suggestions: [] };
            }
          }
        }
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
  retain();
  editor?.dispose();
  providers.forEach((p) => p.dispose());
});
defineExpose({ currentStatement, selection, formatQuery, cursor });
</script>
<template><div ref="host" class="editor"></div></template>
