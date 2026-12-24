import { test, expect, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
async function enter(page: Page, text: string) {
  await page.locator(".monaco-editor .view-lines").first().click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText(text);
}
test("选区重跑、改动提示与失败后保留原结果", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".pages")).toContainText("共 96 行");
  await enter(page, "SELECT 11 AS a;\nSELECT 22 AS b;");
  await page.keyboard.press("Shift+Home");
  await page.locator(".play").click();
  const cell = page.locator(".cell-value").first();
  await expect(cell).toHaveText("22");
  await page.getByTitle("重新执行", { exact: true }).click();
  await expect(cell).toHaveText("22");
  await enter(page, "SELECT * FROM missing_table");
  await expect(page.locator(".notice")).toContainText("SQL 已改动");
  await page.locator(".play").click();
  await expect(page.locator(".notice")).toContainText("missing_table");
  await expect(cell).toHaveText("22");
});
test("数字排序、选区统计和 CSV 中的 NULL、负数及公式防护", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".pages")).toContainText("共 96 行");
  await enter(page, "SELECT 2 AS n UNION ALL SELECT 100 UNION ALL SELECT 10");
  await page.locator(".play").click();
  await expect(page.locator(".pages")).toContainText("共 3 行");
  const heading = page.locator(".col-heading").first(),
    cells = page.locator(".cell-value");
  await heading.click();
  await expect(cells).toHaveText(["2", "10", "100"]);
  await heading.click();
  await expect(cells).toHaveText(["100", "10", "2"]);
  await cells.first().click();
  await cells.last().click({ modifiers: ["Shift"] });
  await expect(page.locator(".pages")).toContainText("和 112");
  await enter(
    page,
    "SELECT NULL AS missing,'' AS blank,'NULL' AS txt,-12.5 AS n,'=1+1' AS formula,'update' AS action_name",
  );
  await page.locator(".play").click();
  await expect(cells.last()).toHaveText("update");
  const ready = page.waitForEvent("download");
  await page.getByTitle("导出 CSV").click();
  const file = await ready;
  expect(await readFile(await file.path(), "utf8")).toContain(
    '\\N,"","NULL","-12.5","\'=1+1","update"',
  );
});
test("刷新保留筛选，重新认证默认长期保存并允许取消", async ({ page }) => {
  await page.addInitScript(() => {
    let remember = false;
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [
                {
                  id: "mock",
                  remembered: remember,
                  profile: {
                    kind: "postgres",
                    database: "demo",
                    name: "隔离连接",
                    host: "127.0.0.1",
                    username: "test",
                    port: 5432,
                    env: "dev",
                  },
                },
              ],
              drivers: ["postgres"],
            };
          if (cmd === "execute") {
            if (!remember) throw "需要重新认证";
            return { objects: ["public.demo"], version: "dev", paging: true };
          }
          if (cmd === "unlock") {
            if (args.password !== "test-only" || !args.remember)
              throw "认证参数错误";
            remember = args.remember;
            return;
          }
        },
      },
    });
  });
  await page.goto("/");
  await expect(page.locator(".pages")).toContainText("共 96 行");
  await page.getByLabel("筛选结果").fill("青禾");
  await page.getByTitle("重新执行", { exact: true }).click();
  await expect(page.locator(".pages")).toContainText("共 12 行");
  await page.getByTitle("隔离连接", { exact: true }).click();
  const option = page.getByRole("checkbox", { name: /长期记住密码/ });
  await expect(option).toBeChecked();
  const fields = page.locator(".unlock-fields");
  await expect
    .poll(() =>
      fields.evaluate((group) => {
        const [password, remember] = group.children;
        return Math.round(
          remember.getBoundingClientRect().top -
            password.getBoundingClientRect().bottom,
        );
      }),
    )
    .toBe(12);
  await page.getByText(/长期记住密码（macOS 钥匙串）/).click();
  await expect(option).not.toBeChecked();
  await page.getByText(/长期记住密码（macOS 钥匙串）/).click();
  await expect(option).toBeChecked();
  await page.getByPlaceholder("连接密码").fill("test-only");
  await page.getByPlaceholder("连接密码").press("Enter");
  await expect(page.getByTitle("预览 public.demo")).toBeVisible();
  await expect(page.getByPlaceholder("连接密码")).toBeHidden();
});

test("MongoDB 投影、索引、脱敏文档树和分页", async ({ page }) => {
  await page.addInitScript(() => {
    const profile = {
      kind: "mongo",
      name: "文档隔离库",
      database: "store",
      host: "127.0.0.1",
      port: 27017,
      username: "test",
      env: "dev",
    };
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return { profiles: [{ id: "doc", profile }], drivers: ["mongo"] };
          if (cmd !== "execute") return;
          if (args.action === "catalog")
            return { objects: ["items"], version: "dev" };
          if (args.action === "mongo_indexes") return { indexes: ["price:-1"] };
          if (args.action === "mongo_page") {
            const q = JSON.parse(args.text);
            return {
              columns: ["_id", "文档"],
              rows: [
                [
                  String(q.skip),
                  JSON.stringify({
                    price: { $numberInt: "21" },
                    token: "private-test-value",
                  }),
                ],
              ],
              more: !q.skip,
              stable: true,
            };
          }
          throw Error("请求不正确");
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("文档隔离库", { exact: true }).click();
  await page.getByTitle("预览 items").click();
  await expect(page.locator(".grid")).not.toContainText("private-test-value");
  await page.getByText("投影与排序", { exact: true }).click();
  await expect(page.locator(".ant-modal")).toContainText("price:-1");
  await page.locator(".ant-modal textarea").first().fill('{"price":1}');
  await page.getByText("应用并刷新").click();
  await page.getByTitle("下一页", { exact: true }).click();
  await expect(page.locator(".cell-value").first()).toHaveText("50");
  await page.locator(".cell-value").last().dblclick();
  await page.getByText("查看树形结构").click();
  await expect(page.locator(".detail")).toContainText("price");
  await expect(page.locator(".detail")).not.toContainText("private-test-value");
});
test("只读脚本分割与切换结果，不将问号参数拼入 SQL", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [
                {
                  id: "pg",
                  profile: {
                    kind: "postgres",
                    database: "demo",
                    name: "脚本测试",
                    host: "127.0.0.1",
                    username: "test",
                    port: 5432,
                    env: "dev",
                  },
                },
              ],
              drivers: ["postgres"],
            };
          if (cmd === "execute" && args.action === "catalog")
            return { objects: [], version: "dev", paging: true };
          if (cmd === "execute" && args.action === "script") {
            const request = JSON.parse(args.text);
            if (
              request.sql.length !== 2 ||
              request.sql[1] !== "SELECT ?" ||
              request.args[1][0] !== 42
            )
              throw Error("参数错误");
            return {
              results: ["one;two", "42"].map((x) => ({
                columns: ["a"],
                rows: [[x]],
              })),
            };
          }
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("脚本测试", { exact: true }).click();
  await enter(page, "SELECT 'one;two'; SELECT ?;");
  await page.getByText("脚本", { exact: true }).click();
  await page.getByLabel("脚本参数").fill("[[],[42]]");
  await page.getByText("运行脚本", { exact: true }).click();
  await expect(page.locator(".cell-value").first()).toHaveText("one;two");
  await page.getByLabel("脚本结果").selectOption("1");
  await expect(page.locator(".cell-value").first()).toHaveText("42");
});

test("粘贴保留制表符、换行和引号，格式错误禁止部分生效", async () => {
  const { parseTsv, resultCell, atCursor } = await import("../src/api/sql");
  const cells = ["a\tb", "a\nb", 'a"b'];
  expect(parseTsv(cells.map((v) => resultCell(v)).join("\t"))).toEqual([cells]);
  expect(() => parseTsv('a\tb\n"missing')).toThrow();
  expect(resultCell("-12.5", "csv", true)).toBe('"-12.5"');
  expect(resultCell("-12.5", "csv", false)).toBe('"\'-12.5"');
  expect(atCursor("SELECT 'one;two'; SELECT 42;", 20)).toBe("SELECT 42");
});
