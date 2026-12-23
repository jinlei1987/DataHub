export interface Definition {
  name: string;
  type: string;
  length: number | null;
  scale: number | null;
  nullable: boolean;
  defaultMode: "none" | "constant" | "now" | "null" | "special";
  defaultValue: string;
  comment: string;
  primary: boolean;
  suffix: string;
  locked: string;
}

export const defaultLabels = {
  none: "无默认值",
  constant: "常量",
  now: "当前时间",
  null: "NULL",
  special: "特殊表达式",
};
export function defaultLabel(f: Definition) {
  return f.defaultMode === "constant"
    ? JSON.stringify(f.defaultValue)
    : defaultLabels[f.defaultMode];
}
export function patch(f: Definition, original: string) {
  const {
    name,
    type,
    length,
    scale,
    nullable,
    defaultMode,
    defaultValue,
    comment,
  } = f;
  return {
    original,
    name,
    type,
    length,
    scale,
    nullable,
    defaultMode,
    defaultValue,
    comment,
  };
}
export function changed(old: Definition | undefined, next: Definition) {
  return (
    !old ||
    old.name !== next.name ||
    old.type !== next.type ||
    old.length !== next.length ||
    old.scale !== next.scale ||
    old.nullable !== next.nullable ||
    old.defaultMode !== next.defaultMode ||
    old.defaultValue !== next.defaultValue ||
    old.comment !== next.comment
  );
}
export function describe(f: Definition) {
  const size =
    f.length === null
      ? ""
      : "(" + f.length + (f.scale === null ? "" : ", " + f.scale) + ")";
  return f.type + size + f.suffix;
}
export function differences(previous: Definition[], draft: Definition[]) {
  return draft.flatMap((row, index) => {
    const old = previous[index];
    if (!changed(old, row)) return [];
    const changes = [
      ["字段名", old?.name, row.name],
      ["类型", old && describe(old), describe(row)],
      [
        "允许空",
        old ? (old.nullable ? "是" : "否") : undefined,
        row.nullable ? "是" : "否",
      ],
      ["默认值", old && defaultLabel(old), defaultLabel(row)],
      ["注释", old?.comment, row.comment],
    ].filter(([, a, b]) => a !== b);
    return [{ edit: patch(row, old?.name ?? ""), changes }];
  });
}
