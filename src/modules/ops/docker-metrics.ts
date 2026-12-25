export interface Stats {
  CPUPerc: string;
  MemUsage: string;
  MemPerc?: string;
  NetIO: string;
  BlockIO: string;
}
export interface Sample {
  time: number;
  values: (number | null)[];
  counters: (number | null)[];
  raw: Stats;
}
function bytes(value: string) {
  const m = value?.trim().match(/^([\d.]+)\s*([kmgtp]?)i?b$/i);
  return m && Number.isFinite(Number(m[1]))
    ? Number(m[1]) *
        (/ib/i.test(value) ? 1024 : 1000) **
          " kmgtp".indexOf(m[2].toLowerCase() || " ")
    : null;
}
function pair(value: string) {
  const [a, b] = (value || "").split("/");
  return [bytes(a), bytes(b)];
}
function percent(v?: string) {
  const n = parseFloat(v || "");
  return Number.isFinite(n) ? n : null;
}
export function sample(previous: Sample[], s: Stats) {
  const time = Date.now(),
    last = previous.at(-1),
    counters = [...pair(s.NetIO), ...pair(s.BlockIO)];
  const rates = counters.map((n, i) => {
    const before = last?.counters[i];
    // 中断、重启或计数器复位时不把缺失读数画成零流量。
    if (
      n == null ||
      before == null ||
      !last ||
      n < before ||
      time <= last.time ||
      time - last.time > 12000
    )
      return null;
    return ((n - before) * 1000) / (time - last.time);
  });
  const [mem, max] = pair(s.MemUsage);
  const values = [
    percent(s.CPUPerc),
    percent(s.MemPerc) ?? (max && mem !== null ? (100 * mem) / max : null),
    ...rates,
  ];
  return [
    ...previous.filter((v) => v.time >= time - 1800000).slice(-899),
    { time, counters, values, raw: s },
  ];
}
