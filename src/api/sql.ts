// 只在 SQL 代码区定位分号和参数。保留位置，不在字符串、标识符和注释内分割。
export function codeOnly(text: string) {
  return text.replace(
    /'(?:''|\\[\s\S]|[^'\\])*'|"(?:""|[^"])*"|`(?:``|[^`])*`|--[^\n]*|\/\*[\s\S]*?\*\/|(\$\w*\$)[\s\S]*?\1/g,
    (m) => " ".repeat(m.length),
  );
}
export function atCursor(text: string, offset: number) {
  const code = codeOnly(text);
  let start = 0;
  for (let i = 0; i <= code.length; i++) {
    if (i < code.length && code[i] !== ";") continue;
    if (offset <= i || (offset === i + 1 && !code.slice(i + 1).trim()))
      return text.slice(start, i).trim();
    start = i + 1;
  }
  return "";
}
export function resultCell(
  value: string | null,
  format: "csv" | "tsv" = "tsv",
  numeric = false,
) {
  if (value === null) return "\\N";
  // 表格公式保护只给文本加前缀，纯负数保留符号。文本中的反斜线与空值记号区分。
  const v = value.startsWith("\\") ? "\\" + value : value;
  const safe =
    format === "csv" && !(numeric && /^-\d+(?:\.\d+)?(?:e[+-]?\d+)?$/i.test(v))
      ? v.replace(/^\s*[=+@-]/, (m) => "'" + m)
      : v;
  return format === "csv" || /["\t\r\n]/.test(safe)
    ? '"' + safe.replaceAll('"', '""') + '"'
    : safe;
}

// 与复制选区的 TSV 引号、双引号及换行规则一致。先完整解析，再修改草稿。
export function parseTsv(input: string, comma = false) {
  if (input.length > (comma ? 16_000_000 : 1_000_000))
    throw Error("粘贴内容过大");
  const result: string[][] = [[]];
  let value = "",
    quoted = false,
    closed = false;
  const text = input.replace(/\r?\n$/, "");
  for (let i = 0; i <= text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        value += '"';
        i++;
      } else if (c === '"') {
        quoted = false;
        closed = true;
      } else if (i === text.length) throw Error("引号未闭合");
      else value += c;
    } else if (
      i === text.length ||
      c === (comma ? "," : "\t") ||
      c === "\n" ||
      c === "\r"
    ) {
      result.at(-1)!.push(value);
      value = "";
      closed = false;
      if (c === "\r" && text[i + 1] === "\n") i++;
      if (c === "\r" || c === "\n") result.push([]);
      if (result.length > (comma ? 10001 : 100) || result.at(-1)!.length > 100)
        throw Error(
          comma ? "最多导入 10000 行、100 列" : "单次最多粘贴 100 格",
        );
    } else if (closed) throw Error("粘贴格式无效");
    else if (c === '"' && !value) quoted = true;
    else value += c;
  }
  if (comma) return result;
  if (
    result.some((r) => r.length !== result[0].length) ||
    result.length * result[0].length > 100
  )
    throw Error("请粘贴不超过 100 格的矩形选区");
  return result;
}
