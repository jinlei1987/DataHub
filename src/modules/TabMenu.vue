<script setup lang="ts">
import { shortcut } from "../api/client";
import {
  Menu as AMenu,
  MenuItem as AMenuItem,
  MenuDivider as AMenuDivider,
} from "ant-design-vue";
import {
  Undo2,
  X,
  PanelLeftClose,
  PanelRightClose,
  Layers,
  XCircle,
} from "lucide-vue-next";
import { useWorkspace, type CloseScope } from "../stores/workspace";
const ws = useWorkspace(),
  props = defineProps<{ anchor: string }>();
const actions = [
  ["current", "关闭当前标签", X, shortcut("⌘ W")],
  ["others", "关闭其他标签", Layers, ""],
  ["left", "关闭左侧标签", PanelLeftClose, ""],
  ["right", "关闭右侧标签", PanelRightClose, ""],
  ["all", "关闭全部标签", XCircle, shortcut("⇧ ⌘ W")],
] as const;
function invoke(cmd: string) {
  const key = props.anchor;
  const t = ws.tabs.find((t) => t.key === key);
  if (cmd === "search") {
    ws.findTabs = true;
    return;
  }
  if (t && cmd === "pin") {
    t.pinned = !t.pinned;
    return;
  }
  if (t && cmd === "rename") {
    ws.rename = t.key;
    return;
  }
  if (t && cmd === "duplicate") {
    ws.create(t.id, t.name + " 副本", t.text);
    return;
  }
  if (cmd === "restore") ws.reopen();
  else ws.close(key, cmd as CloseScope);
}
</script>
<template>
  <a-menu @click="({ key }) => invoke(String(key))">
    <a-menu-item
      v-for="[cmd, label, icon, shortcut] in actions"
      :key="cmd"
      :disabled="!ws.targets(anchor, cmd).length"
      ><div class="tab-command">
        <component :is="icon" />{{ label
        }}<kbd v-if="shortcut">{{ shortcut }}</kbd>
      </div></a-menu-item
    >
    <a-menu-divider />
    <a-menu-item key="pin">{{
      ws.tabs.find((t) => t.key === anchor)?.pinned ? "取消固定" : "固定标签"
    }}</a-menu-item>
    <a-menu-item key="rename">重命名标签</a-menu-item>
    <a-menu-item
      key="duplicate"
      v-if="ws.tabs.find((t) => t.key === anchor)?.view === 'query'"
      >复制查询标签</a-menu-item
    >
    <a-menu-item key="search">查找标签</a-menu-item>
    <a-menu-item key="restore" :disabled="!ws.closed.length"
      ><div class="tab-command">
        <Undo2 />重新打开关闭的标签<kbd>{{ shortcut("⇧ ⌘ T") }}</kbd>
      </div></a-menu-item
    >
  </a-menu>
</template>
<style scoped>
.tab-command {
  display: flex;
  align-items: center;
  gap: var(--gap);
  min-width: calc(var(--xl) * 11);
  padding: var(--sm) 0;
}
.tab-command kbd {
  margin-left: auto;
  color: var(--secondary);
  font-size: var(--small);
}
</style>
