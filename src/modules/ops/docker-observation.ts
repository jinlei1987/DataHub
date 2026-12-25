import type { Details } from "./docker-details.vue";
export interface Observation {
  id: string;
  name: string;
  image: string;
  service: string;
  state: string;
  ports: Details["ports"];
  depends: { name: string; condition: string }[];
  health: string | null;
  streak: number;
  exit: number;
  oom: boolean;
  engineError: boolean;
  restarts: number;
  policy: string;
  started: string;
  finished: string;
}
export const states: Record<string, string> = {
  running: "运行中",
  paused: "已暂停",
  created: "已创建",
  exited: "已退出",
  dead: "异常",
  restarting: "重启中",
  removing: "移除中",
};
export function status(r: Observation) {
  if (r.state !== "running") return states[r.state] || r.state;
  return (
    (
      { healthy: "健康", unhealthy: "不健康", starting: "检查中" } as Record<
        string,
        string
      >
    )[r.health || ""] || "运行中"
  );
}
export function alerting(r: Observation) {
  return (
    r.oom ||
    r.engineError ||
    r.health === "unhealthy" ||
    ["dead", "restarting"].includes(r.state) ||
    (r.state === "exited" && r.exit !== 0)
  );
}
