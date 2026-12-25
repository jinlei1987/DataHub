import { Channel } from "@tauri-apps/api/core";
import { defineStore } from "pinia";
import { ref } from "vue";
import { message } from "ant-design-vue";
import { api } from "../api/client";

type Phase =
  | "queued"
  | "scanning"
  | "verifying"
  | "running"
  | "done"
  | "failed"
  | "cancelled";
interface Progress {
  phase: Phase;
  bytes: number;
  total: number;
  count: number;
  completed: number;
  current?: string;
}
interface Selection {
  rootId: string;
  local: string;
  remote: string;
  action: "upload" | "download";
  name: string;
}
export interface Transfer extends Progress {
  id: string;
  host: string;
  session: string;
  request: Selection;
  path: string;
  speed: number;
  error: string;
  paused: boolean;
  stopping: boolean;
  pending: boolean;
}
export function sizeLabel(bytes: number) {
  if (bytes < 1024) return bytes + " B";
  const i = Math.min(4, Math.floor(Math.log(bytes) / Math.log(1024)));
  return (
    (bytes / 1024 ** i).toFixed(1) + " " + ["B", "KiB", "MiB", "GiB", "TiB"][i]
  );
}
export const activeJob = (j: Transfer) =>
  !["done", "failed", "cancelled"].includes(j.phase);

// 队列跟随主机而不是文件面板。收起面板、切换分屏时不销毁进度通道。
export const useTransfers = defineStore("ssh-transfers", () => {
  const jobs = ref<Transfer[]>([]);
  async function run(job: Transfer, session: string, retry = false) {
    job.session = session;
    job.speed = 0;
    job.paused = false;
    job.stopping = false;
    job.error = "";
    job.phase = "queued";
    let stamp = performance.now(),
      start = job.bytes;
    const output = new Channel<Progress>();
    output.onmessage = (update) => {
      if (!activeJob(job)) return;
      const now = performance.now();
      if (
        update.phase !== "running" ||
        job.phase !== "running" ||
        job.paused ||
        update.bytes < start
      ) {
        stamp = now;
        start = update.bytes;
        job.speed = 0;
      } else if (now - stamp >= 350) {
        job.speed = Math.round(((update.bytes - start) * 1000) / (now - stamp));
        stamp = now;
        start = update.bytes;
      }
      Object.assign(job, update);
    };
    try {
      const result = await api<{
        bytes: number;
        cancelled: boolean;
        completed: number;
      }>("ssh_transfer", {
        session,
        id: job.id,
        request: retry ? null : job.request,
        output,
      });
      job.phase = result.cancelled ? "cancelled" : "done";
      job.bytes = result.bytes;
      job.completed = result.completed;
      if (!result.cancelled) job.total = result.bytes;
    } catch (e) {
      job.phase = "failed";
      job.error = e instanceof Error ? e.message : String(e);
    } finally {
      job.paused = false;
      job.stopping = false;
    }
  }
  function add(
    host: string,
    session: string,
    request: Selection,
    path: string,
  ) {
    jobs.value.push({
      host,
      session,
      request,
      path,
      id: crypto.randomUUID(),
      phase: "queued",
      bytes: 0,
      total: 0,
      count: 0,
      completed: 0,
      speed: 0,
      error: "",
      paused: false,
      stopping: false,
      pending: false,
    });
    void run(jobs.value[jobs.value.length - 1], session);
  }
  async function control(
    job: Transfer,
    action: "pause" | "resume" | "cancel" | "forget",
  ) {
    if (job.pending) return;
    job.pending = true;
    try {
      if (action !== "forget" || job.phase === "failed") {
        await api("ssh_transfer_control", { id: job.id, action });
      }
      if (action === "forget")
        jobs.value = jobs.value.filter((j) => j.id !== job.id);
      else if (activeJob(job)) {
        job.paused = action === "pause";
        job.stopping = action === "cancel";
      }
    } catch (e) {
      message.error(String(e));
    } finally {
      job.pending = false;
    }
  }
  function retry(job: Transfer, session: string) {
    if (job.phase === "failed" && !job.pending) void run(job, session, true);
  }
  return { jobs, add, control, retry };
});
