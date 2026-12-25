<script setup lang="ts">
import { ref, computed, watch, nextTick, onBeforeUnmount } from "vue";
import { Input as AInput, Modal as AModal, message } from "ant-design-vue";
import { RE2JS } from "re2js";
import { api } from "../../api/client";
import { mask, isSensitiveName } from "../../api/privacy";
const props = defineProps<{ session: string; visible: boolean }>();
const files = ref<
  {
    path: string;
    lines: string[];
    error: string;
    offset?: number;
    version?: string;
    partial?: boolean;
    rotated?: boolean;
  }[]
>([]);
const path = ref(""),
  search = ref(""),
  paused = ref(false),
  busy = ref(false),
  area = ref<HTMLElement>(),
  time = ref("");
const regex = ref(false),
  context = ref(false);
const matcher = computed(() => {
  if (!regex.value || !search.value) return;
  try {
    return RE2JS.compile(search.value, RE2JS.CASE_INSENSITIVE);
  } catch {
    return null;
  }
});
const panels = computed(() =>
  files.value.map((f) => {
    const query = search.value.toLowerCase(),
      pattern = matcher.value;
    const hits = f.lines.map((line) => {
      if (pattern === null) return;
      if (pattern) {
        const m = pattern.matcher(line);
        if (m.find()) return [Number(m.start()), Number(m.end())];
        return;
      }
      const i = line.toLowerCase().indexOf(query);
      if (i >= 0) return [i, i + query.length];
    });
    return {
      ...f,
      lines: f.lines.flatMap((line, i) => {
        const hit = hits[i];
        if (
          !hit &&
          (!context.value ||
            !hits.slice(Math.max(0, i - 2), i + 3).some(Boolean))
        )
          return [];
        const [a, b] = hit ?? [0, 0];
        return [
          {
            before: line.slice(0, a),
            match: line.slice(a, b),
            after: line.slice(b),
            bad: /\b(error|fatal|panic|exception|failed)\b|异常|错误/i.test(
              line,
            ),
          },
        ];
      }),
    };
  }),
);
let revision = 0,
  timer: ReturnType<typeof setTimeout> | undefined;
function safeLine(line: string) {
  return isSensitiveName(line) ||
    /authorization|bearer\s|-----BEGIN |:\/\/[^/\s]+@/i.test(line)
    ? "[敏感行已隐藏]"
    : mask(line);
}
const archive = ref(""),
  older = ref<string[]>([]),
  before = ref(0),
  reading = ref(false),
  from = ref(""),
  until = ref(""),
  keyword = ref("");
const filtered = computed(() => {
  let stamp = "";
  return older.value.filter((line) => {
    const match = line.match(/\d{4}-\d\d-\d\d[ T]\d\d:\d\d/);
    if (match) stamp = match[0].replace(" ", "T");
    return (
      (!from.value || stamp >= from.value) &&
      (!until.value || (!!stamp && stamp <= until.value)) &&
      line.toLowerCase().includes(keyword.value.toLowerCase())
    );
  });
});
async function history(input: string, more = false) {
  if (reading.value) return;
  if (!more) {
    archive.value = input;
    older.value = [];
    before.value = 0;
    keyword.value = from.value = until.value = "";
  }
  reading.value = true;
  const i = input.lastIndexOf("/");
  try {
    const page = await api<{ lines: string[]; before: number }>("ssh_files", {
      session: props.session,
      request: {
        action: "history",
        remote: input.slice(0, i) || "/",
        name: input.slice(i + 1),
        offset: before.value,
      },
    });
    if (input !== archive.value) return;
    older.value = [...page.lines.map(safeLine), ...older.value].slice(0, 10000);
    before.value = page.before;
  } catch (e) {
    message.error(mask(String(e)));
  } finally {
    reading.value = false;
  }
}
function add(input: string) {
  const name = input.trim();
  if (
    !/^\/.*[^/]$/.test(name) ||
    name.includes("//") ||
    name.split("/").some((part) => part === ".." || part === ".")
  )
    return message.warning("请输入远端文件的绝对路径");
  if (name.endsWith(".gz")) return void history(name);
  if (files.value.some((f) => f.path === name)) return;
  if (files.value.length >= 4) return message.warning("最多同时跟踪 4 个文件");
  files.value.push({ path: name, lines: [], error: "" });
  path.value = "";
  paused.value = false;
  restart();
}
defineExpose({ add });
function stop() {
  revision++;
  clearTimeout(timer);
  busy.value = false;
}
function restart() {
  stop();
  if (props.visible && !paused.value && files.value.length)
    void refresh(revision);
}
async function refresh(v: number) {
  busy.value = true;
  await Promise.all(
    files.value.map(async (f) => {
      const i = f.path.lastIndexOf("/");
      try {
        const result = await api<{
          lines: string[];
          version?: string;
          offset: number;
          reset: boolean;
          partial: boolean;
        }>("ssh_files", {
          session: props.session,
          request: {
            action: "tail",
            offset: f.offset,
            version: f.version,
            remote: f.path.slice(0, i) || "/",
            name: f.path.slice(i + 1),
          },
        });
        if (v !== revision) return;
        if (result.reset || !result.version) {
          f.lines = [];
          f.rotated = !!f.version && !!result.reset;
        } else if (f.partial) f.lines.pop();
        f.version = result.version;
        f.offset = result.offset;
        f.partial = result.partial;
        f.lines.push(...result.lines.map(safeLine));
        f.lines = f.lines.slice(-500);
        let total = 0;
        for (let k = f.lines.length - 1; k >= 0; k--) {
          total += f.lines[k].length;
          if (total > 65536) {
            f.lines = f.lines.slice(k + 1);
            break;
          }
        }
        f.error = "";
      } catch (e) {
        if (v === revision) f.error = String(e);
      }
    }),
  );
  if (v !== revision) return;
  busy.value = false;
  time.value = new Date().toLocaleTimeString();
  timer = setTimeout(() => refresh(v), 2000);
  await nextTick();
  if (v === revision)
    area.value
      ?.querySelectorAll("pre")
      .forEach((el) => (el.scrollTop = el.scrollHeight));
}
watch([() => props.visible, paused], restart);
onBeforeUnmount(stop);
</script>
<template>
  <a-modal
    :open="!!archive"
    :title="'历史日志 · ' + mask(archive)"
    :width="'80vw'"
    :footer="null"
    @cancel="archive = ''"
  >
    <div class="op-line">
      <button :disabled="reading || !before" @click="history(archive, true)">
        {{ reading ? "读取中…" : before ? "加载更早" : "已到开头" }}
      </button>
      <input type="datetime-local" v-model="from" aria-label="日志开始时间" />
      至
      <input type="datetime-local" v-model="until" aria-label="日志结束时间" />
      <a-input v-model:value="keyword" placeholder="搜索已加载日志" />
    </div>
    <p>
      按日志原始日期和时分筛选 · 向前读取，保留较早的 1 万行 · 匹配
      {{ filtered.length }} 行
    </p>
    <pre class="archive">{{ filtered.join("\n") }}</pre>
  </a-modal>
  <section class="logs" ref="area">
    <header class="op-line">
      <a-input
        v-model:value="path"
        placeholder="远端日志绝对路径"
        @press-enter="add(path)"
      /><button @click="add(path)" :disabled="!path">跟踪</button>
      <a-input
        v-model:value="search"
        placeholder="搜索日志"
        :maxlength="128"
        allow-clear
      />
      <button :aria-pressed="regex" @click="regex = !regex">正则</button>
      <button :aria-pressed="context" @click="context = !context">
        上下文 ±2
      </button>
      <small v-if="matcher === null" role="alert">正则无效</small>
      <button @click="paused = !paused">
        {{ paused ? "继续跟踪" : "暂停" }}
      </button>
      <small
        >{{ busy ? "读取中" : time }} · 每 2 秒 · 500 行内 · 每次 64 KiB</small
      >
    </header>
    <p v-if="!files.length">
      输入日志路径，或从文件管理的「更多」菜单选择「跟踪日志」。
    </p>
    <div v-else class="streams">
      <article v-for="(f, i) in panels" :key="f.path">
        <header class="op-line">
          <b :title="mask(f.path)">{{ mask(f.path) }}</b><span
            class="spacer"
          />{{ f.rotated ? "已轮转 · " : "" }}{{ f.lines.length }} 行<button
            @click="history(f.path)"
          >
            历史</button
          ><button
            title="移除跟踪"
            @click="
              files.splice(i, 1);
              restart();
            "
          >
            ×
          </button>
        </header>
        <small v-if="f.error" role="alert">{{ f.error }} · 正在重试</small>
        <pre><span v-for="(line,n) in f.lines" :key="n" :class="{bad:line.bad}">{{line.before}}<mark v-if="line.match">{{line.match}}</mark>{{line.after}}</span></pre>
      </article>
    </div>
  </section>
</template>
<style scoped>
.archive {
  height: 56vh;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.bad {
  color: var(--red);
}
button[aria-pressed="true"] {
  color: var(--accent);
  background: var(--pale);
}
.logs,
article {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  min-width: 0;
}
header,
p {
  padding: var(--gap) var(--pad);
  white-space: nowrap;
  overflow: auto;
  flex: none;
}
header > * {
  flex: none;
}
header :deep(.ant-input),
header :deep(.ant-input-affix-wrapper) {
  flex: 1;
  min-width: var(--op-field);
}
.streams {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-auto-flow: column;
  grid-auto-columns: minmax(var(--op-input), 1fr);
  grid-template-rows: minmax(0, 1fr);
  overflow: auto;
  gap: var(--sm);
}
b {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  flex: 0 1 auto;
}
pre {
  flex: 1;
  overflow: auto;
  margin: 0;
  padding: var(--pad);
  color: var(--console-ink);
  background: var(--console-bg);
  font: var(--small)/1.6 var(--mono);
}
pre span {
  display: block;
  min-height: 1lh;
}
mark {
  background: var(--pale);
  color: var(--amber);
}
</style>
