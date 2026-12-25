import { shallowRef, reactive } from "vue";
import { invoke } from "@tauri-apps/api/core";

export const unlocked = reactive(new Set<string>());
export const promptAccess = shallowRef<{
  project: string;
  setup: boolean;
  importing: boolean;
  done: (ok: boolean) => void;
}>();
const requests = new Map<string, Promise<void>>();
let queue = Promise.resolve();

// 多个 SSH 窗格、Docker 和数据库并发访问时只显示一个密码框。
export function access(project: string, importing = false): Promise<void> {
  const existing = requests.get(project);
  if (existing) return existing;
  const task = queue
    .then(async () => {
      const status = await invoke<{ configured: boolean; unlocked: boolean }>(
        "project_status",
        { project },
      );
      if (!status.unlocked || importing) {
        const ok = await new Promise<boolean>((done) => {
          promptAccess.value = {
            project,
            setup: !status.configured,
            importing,
            done,
          };
        });
        if (!ok) throw Error("已取消项目解锁");
      }
      unlocked.add(project);
    })
    .finally(() => requests.delete(project));
  queue = task.catch(() => undefined);
  requests.set(project, task);
  return task;
}
export const passwordHint =
  "至少 8 个字符。忘记密码将无法恢复项目凭据和加密副本。";
export function checkPassword(value: string, again: string) {
  if (
    !value.trim() ||
    [...value].length < 8 ||
    new TextEncoder().encode(value).length > 1024
  )
    return "项目密码至少 8 个字符，最多 1024 字节";
  return value !== again ? "两次输入的项目密码不一致" : "";
}
