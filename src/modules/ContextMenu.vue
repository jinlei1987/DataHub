<script setup lang="ts">
import { Menu as AMenu, MenuItem as AMenuItem } from "ant-design-vue";
import { nextTick, onMounted, onUnmounted, ref, shallowRef } from "vue";
type Action = {
  label: string;
  danger?: boolean;
  disabled?: boolean;
  run: () => unknown;
};
const actions = shallowRef<Action[]>([]);
const root = ref<HTMLElement>();
const left = ref(0),
  top = ref(0);
let anchor: Element | null = null;
let origin: DOMRect | undefined;
function scroll(e: Event) {
  if (!anchor || !(e.target instanceof Element) || !e.target.contains(anchor))
    return;
  // 表格选中高亮时内部单元格也会触发 scroll，只有菜单目标移动时才关闭。
  const rect = anchor.getBoundingClientRect();
  if (!anchor.isConnected || origin?.x !== rect.x || origin?.y !== rect.y)
    close();
}
function close() {
  anchor = null;
  actions.value = [];
}
function outside(e: Event) {
  if (!root.value?.contains(e.target as Node)) close();
}
function key(e: KeyboardEvent) {
  if (e.key === "Escape") close();
}
function choose(index: number) {
  const action = actions.value[index];
  if (!action || action.disabled) return;
  close();
  action.run();
}
async function show(e: MouseEvent, items: Action[]) {
  anchor = e.currentTarget as Element;
  origin = anchor.getBoundingClientRect();
  actions.value = items;
  const keyboard = e.type === "click" && !e.detail;
  left.value = keyboard ? origin.left : e.clientX;
  top.value = keyboard ? origin.bottom : e.clientY;
  await nextTick();
  const el = root.value;
  if (!el) return;
  left.value = Math.max(
    0,
    Math.min(left.value, window.innerWidth - el.offsetWidth),
  );
  top.value = Math.max(
    0,
    Math.min(top.value, window.innerHeight - el.offsetHeight),
  );
  el.focus({ preventScroll: true });
}
onMounted(() => {
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("scroll", scroll, true);
  document.addEventListener("keydown", key);
  window.addEventListener("resize", close);
  window.addEventListener("blur", close);
});
onUnmounted(() => {
  document.removeEventListener("pointerdown", outside, true);
  document.removeEventListener("scroll", scroll, true);
  document.removeEventListener("keydown", key);
  window.removeEventListener("resize", close);
  window.removeEventListener("blur", close);
});
defineExpose({ show, close });
</script>
<template>
  <Teleport to="body">
    <div
      v-if="actions.length"
      ref="root"
      tabindex="-1"
      class="context-actions"
      :style="{ left: left + 'px', top: top + 'px' }"
      @contextmenu.prevent
    >
      <a-menu :selectable="false" @click="({ key }) => choose(Number(key))">
        <a-menu-item
          v-for="(item, i) in actions"
          :key="i"
          :danger="item.danger"
          :disabled="item.disabled"
          >{{ item.label }}</a-menu-item
        >
      </a-menu>
    </div>
  </Teleport>
</template>
<style scoped>
.context-actions {
  position: fixed;
  z-index: 999;
  min-width: calc(var(--xl) * 8);
  max-height: 100vh;
  overflow: auto;
  outline: none;
  box-shadow: 0 var(--sm) var(--xl)
    color-mix(in srgb, var(--ink) 16%, transparent);
  border: 1px solid var(--line);
  border-radius: var(--radius);
  background: var(--bg);
}
.context-actions :deep(.ant-menu) {
  border: none;
  font-size: var(--font);
}
.context-actions :deep(.ant-menu-item) {
  height: var(--row);
  line-height: var(--row);
}
</style>
