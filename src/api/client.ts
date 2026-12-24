import { resultCell } from "./sql";
import type { Definition } from "./schema";
import { invoke, isTauri } from "@tauri-apps/api/core";
export const desktop = isTauri();
export const windows = /Windows/i.test(navigator.userAgent);
export const credentialStore = windows ? "Windows 凭据管理器" : "macOS 钥匙串";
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
export const targetLabel = (p: Pick<Profile, "bastion" | "host" | "port">) =>
  p.bastion ? "堡垒机 · " + bindingLabel(p.bastion) : p.host + ":" + p.port;
export interface Profile {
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
export function api<T>(command: string, args?: Record<string, unknown>) {
  if (!desktop)
    return Promise.reject(new Error("请在 OpsHub 桌面端连接外部数据库"));
  return invoke<T>(command, args);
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
