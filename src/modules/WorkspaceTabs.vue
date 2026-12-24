<script setup lang="ts">
import { shortcut } from "../api/client";
import { ref, watch } from "vue";
import { Dropdown as ADropdown, Modal as AModal } from "ant-design-vue";
import {
  FileCode2,
  Table2,
  Columns3,
  Loader2,
  X,
  Plus,
  ChevronDown,
  Undo2,
} from "lucide-vue-next";
import { useWorkspace } from "../stores/workspace";
import TabMenu from "./TabMenu.vue";
const ws = useWorkspace(),
  strip = ref<HTMLElement>();
watch(
  () => ws.active,
  () =>
    strip.value
      ?.querySelector(".active")
      ?.scrollIntoView({ block: "nearest", inline: "nearest" }),
  { flush: "post" },
);
const drag = ref(""),
  value = ref(""),
  term = ref("");
function move(key: string) {
  const i = ws.tabs.findIndex((t) => t.key === drag.value),
    j = ws.tabs.findIndex((t) => t.key === key);
  if (i >= 0 && j >= 0 && i !== j)
    ws.tabs.splice(j, 0, ...ws.tabs.splice(i, 1));
  drag.value = "";
}
watch(
  () => ws.rename,
  (key) => (value.value = ws.tabs.find((t) => t.key === key)?.name || ""),
);
function rename() {
  const tab = ws.tabs.find((t) => t.key === ws.rename);
  if (tab && value.value.trim()) {
    tab.name = value.value.trim();
    ws.rename = "";
  }
}
function duplicate(name: string) {
  return ws.tabs.filter((t) => t.name === name).length > 1;
}
</script>
<template>
  <nav class="tabs" aria-label="工作区标签">
    <div class="tab-scroll" ref="strip">
      <a-dropdown
        v-for="t in ws.tabs"
        :key="t.key"
        :trigger="['contextmenu']"
        :destroy-popup-on-hide="true"
      >
        <button
          class="tab"
          draggable="true"
          @dragstart="drag = t.key"
          @dragend="drag = ''"
          @dragover.prevent
          @drop.prevent="move(t.key)"
          :class="{ active: t.key === ws.active }"
          :aria-pressed="t.key === ws.active"
          :title="
            (t.view === 'query'
              ? ''
              : t.view === 'design'
                ? '设计表 · '
                : '表数据 · ') +
            t.name +
            ' · ' +
            ws.connections.find((c) => c.id === t.id)?.profile.name
          "
          @click="ws.activateTab(t.key)"
          @mousedown.middle.prevent
          @auxclick.middle.prevent="ws.close(t.key)"
        >
          <Loader2 v-if="t.running" class="spin" /><Table2
            v-else-if="t.view === 'data'"
          /><Columns3 v-else-if="t.view === 'design'" /><FileCode2
            v-else
          /><span
            >{{ t.pinned ? "◆ " : "" }}{{ t.name
            }}{{
              duplicate(t.name)
                ? " · " +
                  ws.connections.find((c) => c.id === t.id)?.profile.name
                : ""
            }}</span
          ><small v-if="t.view === 'design'" class="design-tag">设计</small>
          <i v-if="ws.dirtyTab(t)" class="edited" title="内容已修改" />
          <X
            class="close"
            aria-label="关闭标签"
            @click.stop="ws.close(t.key)"
          />
        </button>
        <template #overlay>
          <TabMenu :anchor="t.key" />
        </template>
      </a-dropdown>
    </div>
    <button :title="shortcut('新建查询 ⌘ T')" @click="ws.create(ws.current.id)">
      <Plus />
    </button>
    <span class="spacer" />
    <a-dropdown :trigger="['click']" placement="bottomRight">
      <button title="标签页操作" aria-label="标签页操作">
        <ChevronDown />
      </button>
      <template #overlay>
        <TabMenu :anchor="ws.active" />
      </template>
    </a-dropdown>
  </nav>
  <a-modal
    :open="!!ws.rename"
    title="重命名标签"
    @ok="rename"
    @cancel="ws.rename = ''"
    ><input
      class="tab-input"
      v-model="value"
      maxlength="80"
      @keydown.enter="rename"
  /></a-modal>
  <a-modal v-model:open="ws.findTabs" title="查找标签" :footer="null"
    ><input
      type="search"
      class="tab-input"
      placeholder="标签或表名"
      v-model="term"
    />
    <div
      v-for="t in ws.tabs.filter((t) =>
        (t.name + ' ' + (t.object || ''))
          .toLowerCase()
          .includes(term.toLowerCase()),
      )"
      :key="t.key"
    >
      <button
        @click="
          ws.activateTab(t.key);
          ws.findTabs = false;
        "
      >
        {{ t.name }} ·
        {{ ws.connections.find((c) => c.id === t.id)?.profile.name }}
      </button>
    </div></a-modal
  >
  <section v-if="!ws.tab" class="workspace-empty">
    <FileCode2 />
    <h3>暂无打开的查询</h3>
    <p class="muted">
      从左侧选择对象，或在「{{ ws.current.profile.name }}」中新建查询。
    </p>
    <div class="actions">
      <button class="primary" @click="ws.create(ws.current.id)">
        <Plus />新建查询
      </button>
      <button v-if="ws.closed.length" @click="ws.reopen()">
        <Undo2 />重新打开「{{ ws.closed[0].name }}」
      </button>
    </div>
  </section>
  <a-modal
    :open="!!ws.prompt"
    :title="
      ws.prompt?.remove
        ? '移除连接「' + ws.prompt.disconnect + '」？'
        : ws.prompt?.disconnect
          ? '断开连接「' + ws.prompt.disconnect + '」？'
          : '关闭 ' + ws.prompt?.count + ' 个标签？'
    "
    :ok-text="
      ws.prompt?.remove
        ? '移除连接'
        : ws.prompt?.disconnect
          ? '断开连接'
          : '确认关闭'
    "
    cancel-text="取消"
    :mask-closable="false"
    @ok="ws.resolveClose(true)"
    @cancel="ws.resolveClose(false)"
  >
    <template v-if="ws.prompt">
      <p v-if="ws.prompt.dirty">{{ ws.prompt.dirty }} 个标签有未保存的修改。</p>
      <p v-if="ws.prompt.running">
        将请求停止 {{ ws.prompt.running }} 个正在运行的查询。
      </p>
      <p v-if="ws.prompt.disconnect">
        该连接下的标签和最近关闭记录会被清除。{{
          ws.prompt.remove ? "同时移除已保存的凭据。" : ""
        }}数据库内容不变。
      </p>
      <p v-else>
        本次会话内可重新打开最近关闭的 20
        个标签。只保留查询文本，未保存的表结构修改会丢失，退出应用后清空。
      </p>
    </template>
  </a-modal>
</template>
<style scoped>
.edited {
  width: var(--gap);
  height: var(--gap);
  background: var(--accent);
  border-radius: 50%;
  flex: none;
}
.workspace-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  flex: 1;
  gap: var(--pad);
}
.workspace-empty > svg {
  color: var(--accent);
  --icon: calc(var(--xl) * 2);
}
.workspace-empty h3,
.workspace-empty p {
  margin: 0;
}
</style>
