import type { Result } from "./client";
import Worker from "./sandbox.worker?worker";
export function runDemo(sql: string, signal: AbortSignal) {
  return new Promise<Result>((resolve, reject) => {
    const w = new Worker();
    const timer = setTimeout(() => stop("查询超时"), 15000);
    const abort = () => stop("已取消查询");
    function stop(reason?: string) {
      w.terminate();
      clearTimeout(timer);
      signal.removeEventListener("abort", abort);
      if (reason) reject(reason);
    }
    signal.addEventListener("abort", abort, { once: true });
    w.onerror = () => stop("示例库初始化失败");
    w.onmessage = ({ data }) => {
      stop(data.error);
      if (!data.error) resolve(data);
    };
    w.postMessage(sql);
  });
}
