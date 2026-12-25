import { unlocked } from "../api/project-access";
import { ref, watch } from "vue";
import { message } from "ant-design-vue";
import { api, desktop } from "../api/client";
import { mask, isSensitiveName } from "../api/privacy";
import { useWorkspace } from "./workspace";
import { useOps } from "./ops";

export function useWorkspaceSnapshot() {
  const ws = useWorkspace(),
    hub = useOps();
  const remember = ref(
    desktop && localStorage.getItem("remember-workspace") !== "off",
  );
  const identity = (id: string) => {
    const c = ws.resolve(id);
    if (c) return JSON.stringify([hub.owner(id), c.profile]);
  };
  const host = (id: string) => {
    const a = hub.state.assets.find((v) => v.id === id && v.kind === "ssh");
    return (
      a &&
      JSON.stringify([
        a.project,
        a.env,
        a.id,
        a.host,
        a.port,
        a.user,
        a.bastion,
      ])
    );
  };
  function capture(project: string) {
    return {
      queries: ws.tabs
        .filter(
          (t) =>
            t.view === "query" &&
            hub.owner(t.id) === project &&
            !isSensitiveName(t.text) &&
            mask(t.text) === t.text &&
            !/identified\s+by|authorization|:\/\/[^/]*@/i.test(t.text),
        )
        .map((t) => ({
          id: t.id,
          target: identity(t.id),
          name: t.name,
          text: t.text,
          dirty: t.initial !== t.text,
          active: t.key === ws.active,
        })),
      terminals: hub.tabs
        .filter((t) => t.asset.kind === "ssh" && t.asset.project === project)
        .map((t) => ({
          ids: (t.paneHosts || [t.assetId]).map(host),
          layout: t.layout,
          focus: t.focusId,
          dirs: t.dirs,
          active: t.key === hub.page,
        })),
    };
  }
  let pending = Promise.resolve();
  function save(project: string, content: string) {
    pending = pending
      .then(async () => {
        await api("workspace_snapshot", { project, content });
      })
      .catch((e) => {
        message.warning("工作区未保存 · " + String(e));
      });
  }
  const started = new Set<string>();
  async function attach(project: string, initial = false) {
    if (started.has(project)) return;
    started.add(project);
    let timer: number | undefined;
    const snapshot = () => JSON.stringify(capture(project));
    const original = snapshot();
    if (remember.value)
      try {
        const raw = await api<string | null>("workspace_snapshot", {
          project,
          content: null,
        });
        if (raw && original === snapshot()) {
          const data = JSON.parse(raw) as ReturnType<typeof capture>;
          const rows = data.queries.filter(
            (t) =>
              hub.owner(t.id) === project &&
              t.target &&
              identity(t.id) === t.target,
          );
          if (rows.length || data.terminals.length) {
            if (initial && rows.length)
              ws.tabs = ws.tabs.filter((t) => hub.owner(t.id) !== project);
            let key = "";
            for (const t of rows) {
              ws.create(t.id, t.name, t.text);
              if (ws.tab && t.dirty) ws.tab.initial = null;
              if (t.active) key = ws.active;
            }
            if (key) ws.activateTab(key);
            let selected = "";
            for (const t of data.terminals) {
              const hosts = t.ids.map((key) =>
                hub.state.assets.find((a) => key && host(a.id) === key),
              );
              const a = hosts[0];
              if (
                !a ||
                a.project !== project ||
                hosts.some((v) => v?.project !== a.project)
              )
                continue;
              const key = crypto.randomUUID();
              hub.opened.push({
                key,
                assetId: a.id,
                ordinal:
                  1 + hub.opened.filter((v) => v.assetId === a.id).length,
                autoConnect: false,
                paneHosts: hosts.map((v) => v!.id),
                focusId: t.focus,
                layout: t.layout,
                dirs: t.dirs,
              });
              if (t.active) selected = key;
            }
            if (selected) hub.activate(selected);
          }
        }
      } catch (e) {
        started.delete(project);
        message.warning("当前项目未恢复，已暂停自动保存 · " + String(e));
        return;
      }
    if (!unlocked.has(project)) {
      started.delete(project);
      return;
    }
    watch(
      [remember, () => (remember.value ? snapshot() : "")],
      ([enabled, data]) => {
        localStorage.setItem("remember-workspace", enabled ? "on" : "off");
        window.clearTimeout(timer);
        if (enabled) timer = window.setTimeout(() => save(project, data), 400);
        else save(project, "");
      },
    );
  }
  async function start() {
    if (!desktop) return;
    await attach(hub.project, true);
    watch(
      () => Array.from(unlocked),
      (projects) => {
        for (const p of projects) void attach(p);
      },
      { immediate: true },
    );
  }
  return { remember, start };
}
