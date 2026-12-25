import { Modal } from "ant-design-vue";
import { api } from "../../api/client";
import { mask } from "../../api/privacy";
import { h } from "vue";
export interface Container {
  id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  compose: string;
}
export interface Reply {
  cancelled?: boolean;
  rows?: string[][];
  backup?: string;
  file?: string;
  revision?: string;
  text?: string;
  created?: string;
  results?: {
    id: string;
    ok: boolean;
    error?: string;
    logs?: string;
    truncated?: boolean;
  }[];
}
export function scrub(text: string) {
  return mask(
    text
      .replace(/\x1b\[[0-9;]*m/g, "")
      .replace(/(authorization["']?\s*[:=]\s*|bearer\s+).*/gi, "$1******")
      .replace(
        /((?:password|passwd|passphrase|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|credential|密钥|密码)["']?\s*[:=]\s*).*/gi,
        "$1******",
      )
      .replace(/(\w+:\/\/)[^\s/@]+:[^\s/@]+@/g, "$1******@"),
  );
}
export function preview(title: string, detail: string) {
  return new Promise<boolean>((resolve) =>
    Modal.confirm({
      title,
      content: h(
        "div",
        {
          style: {
            whiteSpace: "pre-wrap",
            overflowWrap: "anywhere",
            maxHeight: "50vh",
            overflow: "auto",
          },
        },
        scrub(detail),
      ),
      okText: "继续确认",
      cancelText: "取消",
      onCancel: () => resolve(false),
      onOk: () => resolve(true),
    }),
  );
}
export function request<T = Reply>(
  id: string,
  action: string,
  container = "",
  options: object = {},
  secret?: string,
) {
  return api<T>("docker_request", { id, action, container, options, secret });
}

export function logCursor(logs: string) {
  return logs
    .split("\n")
    .at(-1)
    ?.match(/^\d{4}-\S+Z /)?.[0]
    .trim();
}
export function extendLogs(old: string, next: string) {
  const cursor = old
    .split("\n")
    .at(-1)
    ?.match(/^\d{4}-\S+Z /)?.[0];
  if (!cursor) return next;
  const a = old.split("\n"),
    b = next ? next.split("\n") : [];
  const skip = a.filter((l) => l.startsWith(cursor)).length;
  let dropped = 0;
  return [...a, ...b.filter((l) => !l.startsWith(cursor) || ++dropped > skip)]
    .slice(-2000)
    .join("\n")
    .slice(-2097152);
}
