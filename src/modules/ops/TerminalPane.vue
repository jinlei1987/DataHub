<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch, nextTick } from "vue";
import { Channel } from "@tauri-apps/api/core";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import "@xterm/xterm/css/xterm.css";
import {
  Modal as AModal,
  InputPassword as AInputPassword,
  message,
  Modal,
} from "ant-design-vue";
import {
  Loader2,
  Plug,
  Unplug,
  X,
  ChevronUp,
  ChevronDown,
} from "lucide-vue-next";
import { mask } from "../../api/privacy";
import { api, names } from "../../api/client";
import { copyText } from "../../api/clipboard";
import ContextMenu from "../ContextMenu.vue";
import { useOps, type Asset } from "../../stores/ops";
const props = defineProps<{
  asset: Asset;
  hosts: Asset[];
  docker?: { id: string; container: string; shell: string; name: string };
  tabKey: string;
  visible: boolean;
  autoConnect: boolean;
  number: number;
  active: boolean;
  font: number;
  split: boolean;
}>();
const emit = defineEmits<{
  focus: [];
  remove: [];
  connected: [string];
  cwd: [string];
  host: [string];
  started: [];
  reopen: [];
}>();
const hub = useOps(),
  box = ref<HTMLElement>(),
  menu = ref<InstanceType<typeof ContextMenu>>(),
  query = ref(""),
  search = ref<HTMLInputElement>(),
  searching = ref(false);
const state = ref("待连接"),
  id = ref(""),
  entry = ref(false),
  secret = ref(""),
  ready = ref(false),
  waiting = ref(false);
let term: Terminal | undefined,
  observer: ResizeObserver | undefined,
  retry: ReturnType<typeof setTimeout> | undefined,
  stable: ReturnType<typeof setTimeout> | undefined,
  tries = 0,
  disposed = false;
const fit = new FitAddon(),
  finder = new SearchAddon();
function find() {
  searching.value = true;
  nextTick(() => search.value?.focus());
}
function match(previous = false) {
  if (!query.value) {
    finder.clearDecorations();
    return;
  }
  const ok = previous
    ? finder.findPrevious(query.value)
    : finder.findNext(query.value);
  if (!ok) message.info("未找到匹配文本");
}
function hide() {
  searching.value = false;
  finder.clearDecorations();
  term?.focus();
}
function send(text: string) {
  if (!id.value) return;
  const session = id.value;
  void (
    props.asset.ssh
      ? api("ssh_interact", { session, text, close: false })
      : api("ssh_input", { session, text })
  ).catch((e) => {
    if (id.value === session) message.error(String(e));
  });
}
// 终端报告只用于定位 SFTP，不把收到的控制序列当作 shell 输入。
function reportDirectory(uri: string) {
  if (!id.value || props.docker) return true;
  try {
    const path = uri.startsWith("/")
      ? uri
      : decodeURIComponent(uri.match(/^file:\/\/[^/]*(\/.*)$/)?.[1] ?? "");
    if (
      path.startsWith("/") &&
      path.length <= 4096 &&
      !/[\x00-\x1f\x7f]/.test(path)
    )
      emit("cwd", path);
  } catch {
    /* 忽略不完整的 OSC 转义 */
  }
  return true;
}
function changeDirectory(path?: string) {
  const session = id.value;
  if (
    !session ||
    props.docker ||
    (path !== undefined &&
      (!path.startsWith("/") || /[\x00-\x1f\x7f]/.test(path)))
  )
    return;
  const command = path
    ? "cd -- '" + path.replaceAll("'", "'\\''") + "'"
    : String.raw`__opshub_pwd() { printf '\033]7;%s\007' "$PWD"; }; if [ -n "$ZSH_VERSION" ]; then autoload -Uz add-zsh-hook && add-zsh-hook precmd __opshub_pwd; elif [ -n "$BASH_VERSION" ] && (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0]==5 && BASH_VERSINFO[1]>=1) )); then case "$(declare -p PROMPT_COMMAND 2>/dev/null)" in *__opshub_pwd*) ;; *) PROMPT_COMMAND+=(__opshub_pwd) ;; esac; else echo '需要 Bash 5.1+ 或 Zsh'; fi; __opshub_pwd`;
  Modal.confirm({
    title: path ? "切换终端目录" : "启用目录联动",
    content:
      mask(hub.describe(props.asset)) +
      " · 请确认当前终端停在空白 Shell 提示符。" +
      (path
        ? mask(command)
        : "仅在本次 Bash 5.1+ / Zsh 会话中添加提示符钩子，向文件面板报告当前目录。"),
    okText: "发送到终端",
    cancelText: "取消",
    onOk: () => {
      if (props.active && props.visible && id.value === session)
        send(command + "\r");
    },
  });
}
function paste(text: string) {
  if (!text || !term || !id.value) return;
  const target = id.value;
  const insert = () => {
    if (id.value === target) term?.paste(text);
  };
  if (/[\r\n\x1b]/.test(text))
    Modal.confirm({
      title: "粘贴到当前终端？",
      content: "包含换行或控制字符，可能立即执行命令。",
      okText: "粘贴",
      onOk: insert,
    });
  else insert();
}
async function read() {
  try {
    paste(await navigator.clipboard.readText());
  } catch {
    message.info("请使用系统粘贴快捷键");
  }
}
function context(e: MouseEvent) {
  menu.value?.show(e, [
    {
      label: "复制",
      disabled: !term?.hasSelection(),
      run: () => copyText(term?.getSelection() || ""),
    },
    { label: "粘贴", disabled: !id.value, run: read },
    { label: "全选", run: () => term?.selectAll() },
    { label: "搜索", run: find },
    { label: "清屏", run: () => term?.clear() },
  ]);
}
function close(session: string) {
  void (
    props.asset.ssh
      ? api("ssh_interact", { session, close: true })
      : api("ssh_close", { session })
  ).catch(() => {});
}
function finish(session: string, broken = false) {
  if (id.value !== session || !session) return;
  clearTimeout(stable);
  id.value = "";
  ready.value = false;
  const i = hub.live.indexOf(props.tabKey);
  if (i >= 0) hub.live.splice(i, 1);
  hub.shells = hub.shells.filter((x) => x.session !== session);
  emit("connected", "");
  state.value = "已断开";
  term?.writeln(props.docker ? "\r\n[容器终端已结束]" : "\r\n[SSH 会话结束]");
  const auth = props.asset.ssh;
  if (
    !disposed &&
    broken &&
    !props.docker &&
    auth?.reconnect &&
    (props.asset.hasKey || (auth.mode === "key" && auth.remember)) &&
    tries < 3
  ) {
    const delay = [2, 5, 10][tries++];
    waiting.value = true;
    state.value = delay + " 秒后重连 · " + tries + "/3";
    retry = setTimeout(() => {
      waiting.value = false;
      void start(true);
    }, delay * 1000);
  }
}
function disconnect() {
  clearTimeout(retry);
  waiting.value = false;
  tries = 0;
  state.value = "已断开";
  if (!id.value) return;
  const session = id.value;
  finish(session);
  close(session);
}
function connect() {
  if (id.value || disposed || waiting.value || entry.value) return;
  if (
    !props.docker &&
    props.asset.ssh &&
    !props.asset.hasKey &&
    (!props.asset.ssh.remember || props.asset.ssh.mode === "password")
  ) {
    entry.value = true;
    return;
  }
  void start();
}
async function start(automatic = false) {
  if (!term || id.value || disposed) return;
  const session = crypto.randomUUID(),
    auth = props.asset.ssh,
    password = secret.value;
  secret.value = "";
  entry.value = false;
  if (!automatic) {
    tries = 0;
    term.reset();
  } else term.writeln("\r\n[重新建立会话，不重放命令]");
  id.value = session;
  hub.live.push(props.tabKey);
  state.value = "正在连接";
  try {
    resize();
    const initial = [term.cols, term.rows];
    if (props.visible && props.active) term.focus();
    if (props.docker) {
      const output = new Channel<number[]>();
      const events = new Channel<{ data: number[] } | { end: boolean }>();
      output.onmessage = (bytes) => {
        if (session !== id.value) return;
        if (bytes.length) term?.write(new Uint8Array(bytes));
        else finish(session);
      };
      events.onmessage = (event) => {
        if (session !== id.value) return;
        if ("data" in event) term?.write(new Uint8Array(event.data));
        else finish(session);
      };
      await api("docker_terminal", {
        ...props.docker,
        session,
        size: initial,
        output,
        events,
      });
    } else if (auth) {
      const output = new Channel<{ data: number[] } | { end: boolean }>();
      output.onmessage = (event) => {
        if (session !== id.value) return;
        if ("data" in event) term?.write(new Uint8Array(event.data));
        else finish(session, event.end);
      };
      await api("ssh_connect", {
        id: props.asset.id,
        session,
        secret: password,
        size: initial,
        output,
      });
    } else {
      const output = new Channel<number[]>();
      output.onmessage = (b) => {
        if (session !== id.value) return;
        if (b.length) term?.write(new Uint8Array(b));
        else finish(session);
      };
      await api("ssh_open", {
        id: props.asset.id,
        session,
        cols: term.cols,
        rows: term.rows,
        output,
      });
    }
    if (session !== id.value) {
      close(session);
      return;
    }
    ready.value = true;
    // 登录、指纹确认期间窗口可能已经变形，补发最新的尺寸。
    if (term.cols !== initial[0] || term.rows !== initial[1])
      sendSize(term.cols, term.rows);
    state.value = auth ? "已连接" : "交互会话";
    if (auth && !props.docker) {
      hub.shells.push({
        session,
        assetId: props.asset.id,
        number: props.number,
      });
      emit("connected", session);
    }
    stable = setTimeout(() => {
      tries = 0;
    }, 30000);
  } catch (e) {
    if (session !== id.value) return;
    term.writeln(String(e));
    finish(session, automatic && /网络超时|无法连接 SSH 主机/.test(String(e)));
  }
}
function remove() {
  if (!id.value && !waiting.value) {
    emit("remove");
    return;
  }
  Modal.confirm({
    title: "关闭此终端？",
    content: "仅断开当前分屏的会话。",
    okText: "关闭",
    onOk: () => emit("remove"),
  });
}
function sendSize(cols: number, rows: number) {
  const session = id.value;
  if (!session || !ready.value) return;
  void (
    props.asset.ssh
      ? api("ssh_interact", { session, size: [cols, rows], close: false })
      : api("ssh_resize", { session, cols, rows })
  ).catch(() => {});
}
function resize() {
  if (
    !term ||
    disposed ||
    !props.visible ||
    !box.value?.clientWidth ||
    !box.value.clientHeight
  )
    return;
  fit.fit();
}
let frame = 0;
function scheduleFit() {
  if (disposed) return;
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(resize);
}
function tryAutoConnect() {
  if (!props.autoConnect || !term || disposed) return;
  emit("started");
  connect();
}
watch(() => props.autoConnect, tryAutoConnect, { flush: "post" });
watch(
  () => props.visible,
  (visible) => {
    if (visible) scheduleFit();
  },
  { flush: "post" },
);
watch(
  () => props.font,
  (n) => {
    if (term) {
      term.options.fontSize = n;
      scheduleFit();
    }
  },
);
function chooseHost(e: Event) {
  emit("focus");
  const host = (e.target as HTMLSelectElement).value;
  if (
    !id.value &&
    !waiting.value &&
    !entry.value &&
    props.hosts.some((a) => a.id === host)
  )
    emit("host", host);
}
function onPaste(e: ClipboardEvent) {
  e.preventDefault();
  e.stopPropagation();
  paste(e.clipboardData?.getData("text/plain") || "");
}
onMounted(() => {
  const el = box.value!,
    css = getComputedStyle(el);
  term = new Terminal({
    cursorBlink: true,
    scrollback: 6000,
    fontFamily: css.getPropertyValue("--mono"),
    fontSize: props.font,
    theme: {
      background: css.getPropertyValue("--console-bg").trim(),
      foreground: css.getPropertyValue("--console-ink").trim(),
    },
  });
  term.loadAddon(fit);
  term.loadAddon(finder);
  term.open(el);
  term.parser.registerOscHandler(7, reportDirectory);
  term.parser.registerOscHandler(52, () => true);
  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== "keydown" || !(e.metaKey || (e.ctrlKey && e.shiftKey)))
      return true;
    const k = e.key.toLowerCase();
    if (k === "f") {
      e.preventDefault();
      find();
      return false;
    }
    if (k === "c" && term?.hasSelection()) {
      e.preventDefault();
      void copyText(term.getSelection());
      return false;
    }
    return k !== "v";
  });
  term.onData(send);
  term.onResize(({ cols, rows }) => sendSize(cols, rows));
  observer = new ResizeObserver(scheduleFit);
  observer.observe(el);
  window.addEventListener("resize", scheduleFit);
  window.visualViewport?.addEventListener("resize", scheduleFit);
  void document.fonts.ready.then(scheduleFit);
  resize();
  tryAutoConnect();
});
onBeforeUnmount(() => {
  disposed = true;
  disconnect();
  observer?.disconnect();
  cancelAnimationFrame(frame);
  window.removeEventListener("resize", scheduleFit);
  window.visualViewport?.removeEventListener("resize", scheduleFit);
  term?.dispose();
  term = undefined;
});
defineExpose({ changeDirectory, find, connect, disconnect });
</script>
<template>
  <section
    class="ssh-pane"
    :class="{ active: split && active }"
    @click="emit('focus')"
  >
    <header class="op-line">
      <select
        v-if="split"
        :aria-label="'终端 ' + number + ' 主机'"
        :value="asset.id"
        :title="mask(hub.caption(asset) + ' · ' + hub.describe(asset))"
        :disabled="!!id || waiting || entry"
        @change="chooseHost"
      >
        <option v-for="host in hosts" :key="host.id" :value="host.id">
          {{ names[host.env] }} · {{ mask(host.name) }}
        </option>
      </select>
      <b v-else-if="docker">{{ mask(docker.name) }} · {{ docker.shell }}</b
      ><b v-else>终端 {{ number }}</b>
      <small role="status" class="session-state" :title="state">
        <Loader2
          v-if="waiting || (id && !ready)"
          class="op-loader"
          aria-hidden="true"
        />
        <i v-else-if="ready" class="connected-dot" />
        <span>{{ state }}</span>
      </small>
      <span v-if="!split" class="spacer" />
      <button v-if="id || waiting" @click.stop="disconnect">
        <Unplug />{{ waiting ? "取消重连" : ready ? "断开" : "取消连接" }}
      </button>
      <button v-else class="play" @click="docker ? emit('reopen') : connect()">
        <Plug />{{ docker ? "进入容器" : "连接 SSH" }}
      </button>
      <button v-if="split" title="关闭此终端" @click.stop="remove">
        <X />
      </button>
    </header>
    <div
      class="console-box"
      @focusin="emit('focus')"
      @pointerdown="emit('focus')"
      @paste.capture="onPaste"
      @contextmenu.prevent="context"
    >
      <!-- FitAddon 读取直属父元素的高度，单独提供无内边距的内容区。 -->
      <div class="terminal-surface" ref="box"></div>
    </div>
    <div v-if="searching" class="op-line finder">
      <input
        ref="search"
        v-model="query"
        class="op-text"
        placeholder="搜索终端输出"
        @keydown.enter="match($event.shiftKey)"
        @keydown.esc="hide"
      /><button title="上一个" @click="match(true)"><ChevronUp /></button
      ><button title="下一个" @click="match()"><ChevronDown /></button
      ><button title="关闭搜索" @click="hide"><X /></button>
    </div>
    <ContextMenu ref="menu" />
    <a-modal
      v-model:open="entry"
      title="连接 SSH"
      ok-text="连接"
      @ok="start()"
      @cancel="secret = ''"
      ><a-input-password
        v-model:value="secret"
        autocomplete="new-password"
        :placeholder="
          asset.ssh?.mode === 'key' ? '私钥口令（可留空）' : 'SSH 密码'
        "
        @pressEnter="start()"
    /></a-modal>
  </section>
</template>
<style scoped>
.ssh-pane {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  flex: 1;
  background: var(--bg);
  overflow: hidden;
}
.ssh-pane > header {
  flex: none;
  padding: var(--sm) var(--gap);
  border-top: 2px solid transparent;
}
.terminal-surface :deep(.xterm-viewport) {
  background-color: var(--console-bg);
}
.terminal-surface {
  height: 100%;
  width: 100%;
  overflow: hidden;
}
.ssh-pane header select {
  flex: 1;
  min-width: 0;
  text-overflow: ellipsis;
  background: transparent;
  border: none;
  color: var(--ink);
  font-size: var(--small);
  cursor: pointer;
}
.ssh-pane header select:disabled {
  opacity: 1;
  cursor: default;
  -webkit-text-fill-color: var(--ink);
}
.session-state {
  display: flex;
  align-items: center;
  gap: var(--sm);
  min-width: 0;
}
.connected-dot {
  background: var(--green);
  border-radius: 50%;
  width: var(--gap);
  height: var(--gap);
  flex: none;
}
.session-state span {
  white-space: nowrap;
  text-overflow: ellipsis;
  overflow: hidden;
}
.ssh-pane header button {
  flex: none;
  padding-inline: var(--gap);
}
.active > header {
  border-color: var(--accent);
  background: var(--tint);
}
.finder {
  position: absolute;
  top: var(--head);
  right: var(--gap);
  background: var(--bg);
  padding: var(--sm);
  border-radius: var(--radius);
  z-index: 3;
  box-shadow: var(--shadow);
}
.finder input {
  width: var(--op-field);
}
</style>
