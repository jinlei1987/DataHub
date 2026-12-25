import type { Result } from "./client";
const secret =
  /password|passwd|passphrase|token|secret|api_?key|private_?key|credential|口令|密码|密钥|身份证|手机号/i;
export const isSensitiveName = (name: string) => secret.test(name);
export function mask(text: string) {
  return text
    .replace(/(?<!\d)(\d{6})\d{8}(\d{3}[\dXx])(?!\d)/g, "$1********$2")
    .replace(/(?<!\d)(1[3-9]\d)\d{4}(\d{4})(?!\d)/g, "$1****$2");
}
function redact(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(redact);
  if (value !== null && typeof value === "object")
    return Object.fromEntries(
      Object.entries(value).map(([k, v]) => [
        k,
        secret.test(k) ? "******" : redact(v),
      ]),
    );
  return value;
}
// 复制、筛选与导出共用已脱敏的结果，不向表格二次传递原值。
export function displayResult(result: Result): Result {
  const rows = result.rows.map((row) =>
    row.map((v, i) => {
      if (v === null) return null;
      if (
        secret.test(result.columns[i]) ||
        secret.test(result.originals?.[i] ?? "")
      )
        return "******";
      if (
        /^[\[{]/.test(v.trimStart()) &&
        (secret.test(v) || v.includes("\\u"))
      ) {
        try {
          const parsed = JSON.parse(v);
          const safe = JSON.stringify(redact(parsed));
          return mask(safe === JSON.stringify(parsed) ? v : safe);
        } catch {
          return "******";
        }
      }
      return mask(v);
    }),
  );
  return {
    ...result,
    rows,
    comments: result.comments?.map(mask),
    fields: result.fields?.map((f) => ({
      ...f,
      comment: f.comment ? mask(f.comment) : f.comment,
    })),
  };
}
