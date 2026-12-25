import { access } from "./project-access";
import { resultCell } from "./sql";
import type { Definition } from "./schema";
import { invoke, isTauri } from "@tauri-apps/api/core";
export const desktop = isTauri();
export const windows = /Windows/i.test(navigator.userAgent);
export const credentialStore = "项目密码加密";
export const shortcut = (text: string) =>
  windows ? text.replace("⇧ ", "Shift + ").replace("⌘ ", "Ctrl + ") : text;
export const engines = {
  mysql: ["MySQL", 3306, ""],
  postgres: ["PostgreSQL", 5432, "postgres"],
  dm: ["达梦 DM8", 5236, ""],
  kingbase: ["人大金仓", 54321, "test"],
  gbase8a: ["GBase 8a", 5258, ""],
  gbase8s: ["GBase 8s", 9088, ""],
  gbase8c: ["GBase 8c", 5432, ""],
  redis: ["Redis", 6379, "0"],
  mongo: ["MongoDB", 27017, "admin"],
} as const;
export type Kind = keyof typeof engines;
export interface Binding {
  source: string;
  gateway: string;
  asset: string;
  service: string;
  servicePort: number;
  targetId: string;
  session: string;
}
export const bindingLabel = (b: Binding) =>
  b.gateway + " / " + b.asset + " · " + b.service + ":" + b.servicePort;
export const targetLabel = (
  p: Pick<Profile, "bastion" | "host" | "port" | "tunnel">,
) =>
  p.bastion
    ? "堡垒机 · " + bindingLabel(p.bastion)
    : (p.tunnel ? "SSH · " + p.tunnel.host + " → " : "") +
      p.host +
      ":" +
      p.port;
export interface Profile {
  schema?: string;
  tunnel?: {
    id: string;
    project: string;
    host: string;
    port: number;
    user: string;
    fingerprint: string;
    targetId?: string | null;
  };
  bastion?: Binding;
  name: string;
  kind: Kind;
  host: string;
  port: number;
  env: string;
  database: string;
  username: string;
  server: string;
  tls: boolean;
  driverId?: string;
}
export interface Connection {
  id: string;
  profile: Profile;
  remembered: boolean;
}
export interface Field {
  name: string;
  type: string;
  base: string;
  comment: string | null;
  primary: boolean;
  nullable: boolean;
  generated: boolean;
  editable: boolean;
}
export interface Result {
  definitions?: Definition[];
  schemaVersion?: string;
  types?: string[];
  columnTypes?: string[];
  total?: number;
  stable?: boolean;
  comments?: string[];
  originals?: string[];
  fields?: Field[];
  versions?: string[];
  insertable?: string[];
  object?: string;
  design?: boolean;
  columns: string[];
  rows: (string | null)[][];
  more?: boolean;
  message?: string;
}
export const names: Record<string, string> = {
  local: "本地环境",
  dev: "测试环境",
  prod: "生产环境",
};
export const emptyProfile = (kind: Kind): Profile => ({
  kind,
  name: "",
  // 金仓 V8 驱动在本机对数字回环地址可能抛出 UnknownHostException。
  host: kind === "kingbase" ? "localhost" : "127.0.0.1",
  port: engines[kind][1],
  database: engines[kind][2],
  server: "",
  username: "",
  env: "dev",
  tls: false,
});
export async function api<T>(command: string, args?: Record<string, unknown>) {
  if (!desktop)
    return Promise.reject(new Error("请在 OpsHub 桌面端连接外部数据库"));
  // 只有后端在业务操作之前返回的项目锁信号允许继续，普通错误不重试。
  const handled = new Set<string>();
  for (;;) {
    try {
      return await invoke<T>(command, args);
    } catch (e) {
      const match = /^PROJECT_LOCKED:([0-9a-f-]{36}|)$/.exec(String(e));
      if (!match || handled.has(match[1])) throw e;
      handled.add(match[1]);
      await access(match[1]);
    }
  }
}
export const demo: Connection = {
  id: "demo",
  profile: {
    ...emptyProfile("mysql"),
    name: "零售示例",
    env: "local",
    database: "retail",
    host: "",
    port: 0,
  },
  remembered: false,
};
export function typeOf(c: Connection) {
  return c.id === "demo" ? "sqlite" : c.profile.kind;
}
export function titleOf(c: Connection) {
  return c.id === "demo" ? "SQLite" : engines[c.profile.kind][0];
}
export function exportCsv(r: Result) {
  const content =
    "\uFEFF" +
    [r.columns, ...r.rows]
      .map((row, index) =>
        row
          .map((v, j) =>
            resultCell(v, "csv", !!index && r.columnTypes?.[j] === "numeric"),
          )
          .join(","),
      )
      .join("\r\n");
  if (desktop) return api<boolean>("export_csv", { content });
  const url = URL.createObjectURL(new Blob([content], { type: "text/csv" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = "datahub.csv";
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 5000);
  return Promise.resolve(true);
}
