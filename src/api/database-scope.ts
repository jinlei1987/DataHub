import type { Connection } from "./client";
import { mask } from "./privacy";

// id 使用与 Rust scope 模块相同的层级。根连接保管密码，子节点只指定库和模式。
export const parentId = (id: string) => id.split("/", 1)[0];
export const validNamespace = (name: string, schema = false) =>
  !!name &&
  name.length <= 128 &&
  /^[\p{L}\p{N}_.$-]+$/u.test(name) &&
  (!schema ||
    (!name.includes(".") &&
      !name.startsWith("pg_") &&
      name !== "information_schema"));

export function databaseScope(
  root: Connection,
  database: string,
  schema?: string,
): Connection {
  return {
    ...root,
    id: [parentId(root.id), database, ...(schema ? [schema] : [])].join("/"),
    profile: { ...root.profile, database, schema },
  };
}
export function resolveScope(roots: Connection[], id: string) {
  const [key, db, schema, rest] = id.split("/");
  const root = roots.find((c) => c.id === key);
  if (!root || db === undefined) return root;
  if (
    rest !== undefined ||
    !validNamespace(db) ||
    !["mysql", "postgres"].includes(root.profile.kind) ||
    (schema !== undefined &&
      (root.profile.kind !== "postgres" || !validNamespace(schema, true)))
  )
    return;
  return databaseScope(root, db, schema);
}
export const scopeLabel = (c: Connection) =>
  [c.profile.database, c.profile.schema]
    .filter(Boolean)
    .map((v) => mask(v!))
    .join(" / ");
