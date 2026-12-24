<script setup lang="ts">
import { shortcut } from "../api/client";
import { ref, watch } from "vue";
import { Dropdown as ADropdown, Modal as AModal } from "ant-design-vue";
import {
  LayoutDashboard,
  Sparkles,
  FileCode2,
  MessageSquare,
  Columns3,
  Loader2,
  X,
  Plus,
  ChevronDown,
} from "lucide-vue-next";
import { OBJECT_TYPES } from "./object-types";
import { useWorkspace, type Tab } from "../stores/workspace";
import TabMenu from "./TabMenu.vue";
import { useOps, icons } from "../stores/ops";
import { mask } from "../api/privacy";
const hub = useOps();
const ws = useWorkspace(),
  strip = ref<HTMLElement>();
watch(
  () => [ws.active, hub.page],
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
function tabKind(t: Tab) {
  if (t.view === "design") return "design";
  const name = ws.tabObject(t);
  return name ? ws.objectKind(t.id, name) : "query";
}
const tabTypes = {
  ...OBJECT_TYPES,
  design: { icon: Columns3, title: "设计表" },
  query: { icon: FileCode2, title: "查询" },
};
function tabCaption(tab: (typeof hub.tabs)[number]) {
  return hub.caption({ ...tab.asset, name: hub.tabName(tab) });
}
function duplicate(name: string) {
  return ws.tabs.filter((t) => t.name === name).length > 1;
}
</script>
<template>
  <nav data-tauri-drag-region class="tabs" aria-label="工作区标签">
    <button
      class="space-home"
      :aria-pressed="hub.page === 'home' || hub.page === 'models'"
      @click="hub.ai ? hub.modelCenter() : hub.overview()"
      :title="hub.ai ? '返回模型服务' : '返回项目概览'"
    >
      <component :is="hub.ai ? Sparkles : LayoutDashboard" />
      <span v-if="hub.page === 'home' || hub.page === 'models'">{{
        hub.ai ? "AI 中心" : "项目概览"
      }}</span>
    </button>
    <div class="tab-scroll" ref="strip" data-tauri-drag-region>
      <button
        class="tab"
        v-for="tab in hub.tabs"
        :key="tab.key"
        :class="{ active: hub.page === tab.key }"
        :aria-pressed="hub.page === tab.key"
        :title="mask(tabCaption(tab))"
        @click="hub.activate(tab.key)"
        @auxclick.middle.prevent="hub.close(tab.key)"
      >
        <component
          :is="
            tab.asset.kind === 'model' ? MessageSquare : icons[tab.asset.kind]
          "
        /><span>{{ mask(hub.tabName(tab)) }}</span>
        <X
          class="close"
          aria-label="关闭资源标签"
          @click.stop="hub.close(tab.key)"
        />
      </button>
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
          :class="{ active: !hub.page && t.key === ws.active }"
          :aria-pressed="!hub.page && t.key === ws.active"
          :data-object-kind="tabKind(t)"
          :title="
            tabTypes[tabKind(t)].title +
            ' · ' +
            t.name +
            ' · ' +
            ws.connections.find((c) => c.id === t.id)?.profile.name
          "
          @click="ws.activateTab(t.key)"
          @mousedown.middle.prevent
          @auxclick.middle.prevent="ws.close(t.key)"
        >
          <Loader2 v-if="t.running" class="spin" />
          <component v-else :is="tabTypes[tabKind(t)].icon" /><span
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
    <button
      v-if="!hub.page"
      :title="shortcut('新建查询 ⌘ T')"
      @click="ws.newQuery()"
    >
      <Plus />
    </button>
    <span class="spacer" data-tauri-drag-region />
    <a-dropdown v-if="!hub.page" :trigger="['click']" placement="bottomRight">
      <button title="标签页操作" aria-label="标签页操作">
        <ChevronDown />
      </button>
      <template #overlay>
        <TabMenu :anchor="ws.active" />
      </template>
    </a-dropdown>
    <button
      v-else
      title="查找标签"
      aria-label="查找标签"
      @click="ws.findTabs = true"
    >
      <ChevronDown />
    </button>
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
    <button
      v-for="tab in hub.tabs.filter((t) =>
        tabCaption(t).toLowerCase().includes(term.toLowerCase()),
      )"
      :key="tab.key"
      @click="
        hub.activate(tab.key);
        ws.findTabs = false;
      "
    >
      <component
        :is="tab.asset.kind === 'model' ? MessageSquare : icons[tab.asset.kind]"
      />{{ mask(tabCaption(tab)) }}
    </button>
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
        <component :is="tabTypes[tabKind(t)].icon" /> {{ t.name }} ·
        {{ ws.connections.find((c) => c.id === t.id)?.profile.name }}
      </button>
    </div></a-modal
  >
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
</style>
