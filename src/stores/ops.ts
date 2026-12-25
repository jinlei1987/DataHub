import { parentId } from "../api/database-scope";
import { computed, ref } from "vue";
import { defineStore } from "pinia";
import { Modal, message } from "ant-design-vue";
import { api, names, targetLabel, type Binding } from "../api/client";
import { TerminalSquare, Boxes, Bot } from "lucide-vue-next";

// 表单显式选择内置项目，空值仍表示尚未选择。资源树沿用原有的空归属。
const DEMO_PROJECT_ID = "builtin:demo";
const projectScope = (id: string) => (id === DEMO_PROJECT_ID ? "" : id);

export const labels = { ssh: "SSH 主机", docker: "Docker", model: "模型 API" };
export const icons = { ssh: TerminalSquare, docker: Boxes, model: Bot };
export type Kind = keyof typeof labels;
export interface Asset {
  bastion?: Binding;
  id: string;
  project: string;
  env: string;
  name: string;
  kind: Kind;
  host: string;
  user: string;
  port: number;
  provider: string;
  endpoint: string;
  model: string;
  via: string;
  hasKey?: boolean;
  ssh?: {
    mode: "password" | "key";
    keyPath: string;
    remember: boolean;
    reconnect: boolean;
    fingerprint?: string;
  };
}
interface ResourceTab {
  key: string;
  assetId: string;
  ordinal: number;
  autoConnect: boolean;
  paneHosts?: string[];
  layout?: "columns" | "rows" | "grid";
  dirs?: string[];
  focusId?: string;
}
export interface Inventory {
  projects: { id: string; name: string }[];
  assets: Asset[];
  links: [string, string][];
}
export function blank(kind: Kind, project: string, env: string): Asset {
  return {
    id: "",
    ssh:
      kind === "ssh"
        ? { mode: "password", keyPath: "", remember: true, reconnect: true }
        : undefined,
    name: "",
    kind,
    project,
    env,
    host: "",
    user: "",
    port: kind === "ssh" ? 22 : 0,
    provider: kind === "model" ? "openai" : "",
    endpoint: "",
    via: "",
    model: "",
  };
}
export const useOps = defineStore("ops", () => {
  const state = ref<Inventory>({ projects: [], assets: [], links: [] });
  const projects = computed(() => [
    // 旧版本允许用户自行创建同名项目，保留其名称和编号。
    {
      id: "",
      name: state.value.projects.some((p) => p.name === "演示项目")
        ? "演示项目（内置）"
        : "演示项目",
    },
    ...state.value.projects,
  ]);
  const links = computed(() => new Map(state.value.links));
  const owner = (id: string) => links.value.get(parentId(id)) ?? "";
  const project = ref(""),
    page = ref(""),
    opened = ref<ResourceTab[]>([]);
  const live = ref<string[]>([]);
  const shells = ref<{ session: string; assetId: string; number: number }[]>(
    [],
  );
  const projectName = (id: string) =>
    projects.value.find((p) => p.id === id)?.name || "项目不可用";
  const modelProjectName = (id: string) => (id ? projectName(id) : "未分组");
  const resourceProjects = computed(() =>
    projects.value.map(({ id, name }) => ({ id: id || DEMO_PROJECT_ID, name })),
  );
  const hasProject = (id: string) =>
    resourceProjects.value.some((p) => p.id === id);
  // 所属项目只影响保存，不能覆盖发起操作的资源类型或环境。
  const projectPrompt = ref<{ next: (id: string) => void }>();
  function requestProject(next: (id: string) => void = overview) {
    projectPrompt.value = { next };
  }
  const defaultProject = computed(() => project.value || DEMO_PROJECT_ID);
  const title = computed(() => projectName(project.value));
  const assets = computed(() =>
    state.value.assets.filter(
      (a) => a.kind !== "model" && a.project === project.value,
    ),
  );
  const models = computed(() =>
    state.value.assets.filter((a) => a.kind === "model"),
  );
  // 资源 ID 用于取凭证与发起 IPC，页签 key 只用于定位独立的工作区及其活动会话。
  const tabs = computed(() =>
    opened.value.flatMap((tab) => {
      const asset = state.value.assets.find((a) => a.id === tab.assetId);
      return asset ? [{ ...tab, asset }] : [];
    }),
  );
  const selected = computed(() => {
    const tab = tabs.value.find((t) => t.key === page.value);
    return tab?.focusId
      ? state.value.assets.find((a) => a.id === tab.focusId)
      : tab?.asset;
  });
  function syncPanes(key: string, ids: string[], focusId: string) {
    const tab = opened.value.find((t) => t.key === key);
    if (!tab || !ids.includes(focusId)) return;
    tab.paneHosts = ids;
    tab.focusId = focusId;
    // 原主机的最后一个窗格已关闭，标签改用剩下的主机名，标签实例不销毁。
    if (!ids.includes(tab.assetId)) {
      tab.assetId = ids[0];
      tab.ordinal = nextOrdinal(tab.assetId, key);
    }
  }
  const ai = computed(
    () => page.value === "models" || selected.value?.kind === "model",
  );
  function modelCenter() {
    page.value = "models";
  }
  const dialog = ref<"rename" | "move" | "asset" | "">("");
  const editing = ref<Asset>(),
    moving = ref("");
  function overview(id = project.value) {
    project.value = id;
    page.value = "home";
  }
  function activate(key: string) {
    const tab = tabs.value.find((t) => t.key === key);
    if (!tab) return;
    if (tab.asset.kind !== "model") project.value = tab.asset.project;
    page.value = tab.key;
  }
  function nextOrdinal(id: string, except?: string) {
    return (
      1 +
      Math.max(
        0,
        ...opened.value
          .filter((t) => t.key !== except && t.assetId === id)
          .map((t) => t.ordinal),
      )
    );
  }
  function addTab(a: Asset, autoConnect: boolean) {
    const key = a.kind === "ssh" ? crypto.randomUUID() : a.id;
    const ordinal = nextOrdinal(a.id);
    opened.value.push({ key, assetId: a.id, ordinal, autoConnect });
    activate(key);
    return key;
  }
  function open(a: Asset) {
    const hasHost = (t: ResourceTab) =>
      t.assetId === a.id || t.paneHosts?.includes(a.id);
    const current =
      opened.value.find((t) => t.key === page.value && hasHost(t)) ??
      opened.value.filter(hasHost).at(-1);
    if (!current) return addTab(a, false);
    if (a.kind === "ssh") current.focusId = a.id;
    activate(current.key);
  }
  function openTerminal(a: Asset, previewKey?: string) {
    if (a.kind !== "ssh") return;
    // 首次双击的第一个 click 已建立空页签，直接在该页连接。其他双击必须新建实例。
    const preview = opened.value.find(
      (t) => t.key === previewKey && t.assetId === a.id,
    );
    if (preview && !preview.autoConnect && !live.value.includes(preview.key)) {
      preview.autoConnect = true;
      activate(preview.key);
    } else addTab(a, true);
  }
  function consumeConnect(key: string) {
    const tab = opened.value.find((t) => t.key === key);
    if (tab) tab.autoConnect = false;
  }
  function tabName(tab: ResourceTab & { asset: Asset }) {
    const title =
      tab.ordinal === 1 ? tab.asset.name : tab.asset.name + " · " + tab.ordinal;
    const count = new Set(tab.paneHosts).size;
    return count > 1 ? title + " +" + (count - 1) : title;
  }
  function close(id = page.value) {
    const tab = tabs.value.find((t) => t.key === id);
    if (!tab) return;
    const a = tab.asset;
    const finish = () => {
      opened.value = opened.value.filter((t) => t.key !== id);
      if (page.value === id) {
        const sibling = opened.value
          .filter((t) => t.assetId === a.id || t.paneHosts?.includes(a.id))
          .at(-1);
        if (sibling) activate(sibling.key);
        else if (a.kind === "model") modelCenter();
        else overview();
      }
    };
    if (live.value.includes(id) || a.kind === "model")
      Modal.confirm({
        title: "关闭「" + tabName(tab) + "」？",
        content:
          a.kind === "ssh"
            ? "SSH 会话将断开，远程任务可能仍在运行。"
            : "本次对话将在本机清空，已发送的请求无法撤回。",
        okText: "关闭",
        cancelText: "取消",
        onOk: finish,
      });
    else finish();
  }
  function database(id: string) {
    page.value = "";
    project.value = owner(id);
  }
  function dockerFor(host: Asset) {
    if (host.kind !== "ssh") return;
    const found = state.value.assets.find(
      (a) =>
        a.kind === "docker" &&
        a.via === host.id &&
        a.project === host.project &&
        a.env === host.env,
    );
    if (found) return open(found);
    edit("docker", undefined, host.env);
    if (editing.value) {
      editing.value.via = host.id;
      editing.value.name = host.name + " · Docker";
    }
  }
  function edit(kind: Kind, a?: Asset, env = "dev") {
    if (
      a &&
      tabs.value.some(
        (t) =>
          t.assetId === a.id ||
          t.paneHosts?.includes(a.id) ||
          t.asset.via === a.id,
      )
    ) {
      message.info("请先关闭该资源及关联的运维标签，再编辑连接");
      return;
    }
    editing.value = a
      ? { ...a }
      : blank(kind, kind === "model" ? "" : defaultProject.value, env);
    dialog.value = "asset";
  }
  function describe(a: Asset): string {
    if (a.kind === "ssh") return a.user + "@" + targetLabel(a);
    if (a.kind === "docker")
      return a.via
        ? "SSH · " +
            (state.value.assets.find((h) => h.id === a.via)?.name || "未连接")
        : "本机 Docker";
    return (
      (a.provider === "openai" ? "OpenAI 兼容" : "Ollama") +
      " · " +
      (a.bastion ? targetLabel(a) : a.model || a.endpoint)
    );
  }
  function caption(a: Asset) {
    return [
      a.kind === "model" ? modelProjectName(a.project) : projectName(a.project),
      names[a.env],
      a.name,
    ].join(" / ");
  }
  async function link(id: string, project: string) {
    await api("project_link", { connection: id, project });
    state.value.links = [
      ...state.value.links.filter(([key]) => key !== id),
      [id, projectScope(project)],
    ];
  }
  return {
    state,
    links,
    owner,
    projects,
    resourceProjects,
    projectScope,
    project,
    projectName,
    modelProjectName,
    hasProject,
    projectPrompt,
    requestProject,
    defaultProject,
    title,
    page,
    opened,
    live,
    shells,
    assets,
    models,
    ai,
    modelCenter,
    tabs,
    selected,
    dialog,
    editing,
    moving,
    overview,
    open,
    activate,
    openTerminal,
    dockerFor,
    syncPanes,
    consumeConnect,
    tabName,
    close,
    database,
    edit,
    describe,
    caption,
    link,
  };
});
