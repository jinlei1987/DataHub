import { test, expect } from "@playwright/test";
test("同一连接下子库与模式独立，原查询不切库，断开时统一关闭", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const queries: string[] = [];
    Object.assign(window, {
      isTauri: true,
      queries,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [
                {
                  id: "pg",
                  profile: {
                    kind: "postgres",
                    name: "演示数据库",
                    database: "main",
                    username: "test",
                    host: "localhost",
                    port: 5432,
                    env: "dev",
                  },
                },
              ],
              drivers: ["postgres"],
            };
          if (cmd === "execute" && args.action === "catalog") {
            const [, database = "main", schema = "public"] = args.id.split("/");
            return {
              database,
              databases: ["main", "shop"],
              schema,
              schemas: ["public", "report"],
              objects: [schema + ".items"],
              views: [],
              version: "test",
            };
          }
          if (cmd === "execute") {
            queries.push(args.id);
            return { columns: ["id"], rows: [["1"]] };
          }
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("演示数据库", { exact: true }).click();
  await page.getByTitle("数据库 shop", { exact: true }).click();
  await page.getByTitle("模式 report", { exact: true }).last().click();
  await page.getByTitle("在模式 report 新建查询").last().click();
  await expect(page.locator(".picker")).toContainText("shop / report");
  await page
    .getByRole("button", { name: /^运行 / })
    .first()
    .click();
  await expect
    .poll(() => page.evaluate(() => (window as any).queries))
    .toEqual(["pg/shop/report"]);
  await page.locator(".tab").filter({ hasText: "查询 2" }).click();
  await page
    .getByRole("button", { name: /^运行 / })
    .first()
    .click();
  await expect
    .poll(() => page.evaluate(() => (window as any).queries))
    .toEqual(["pg/shop/report", "pg"]);
  await page
    .getByTitle("演示数据库", { exact: true })
    .click({ button: "right" });
  await page
    .locator(".context-actions .ant-menu-item")
    .filter({ hasText: "断开" })
    .click();
  await expect(page.locator(".tab").filter({ hasText: "查询" })).toHaveCount(0);
});
test("手动事务预览、验证与回滚都使用当前标签", async ({ page }) => {
  await page.addInitScript(() => {
    const actions: string[] = [];
    const tabs = new Set();
    Object.assign(window, {
      isTauri: true,
      actions,
      tabs,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [
                {
                  id: "pg",
                  profile: {
                    kind: "postgres",
                    name: "演示数据库",
                    database: "main",
                    username: "test",
                    host: "localhost",
                    port: 5432,
                    env: "dev",
                  },
                },
              ],
              drivers: ["postgres"],
            };
          if (cmd === "execute")
            return { objects: ["sample"], views: [], version: "test" };
          if (cmd === "sql_session") {
            const r = args.request;
            actions.push(r.action);
            tabs.add(r.tab);
            if (r.action === "preview")
              return {
                verb: "UPDATE",
                table: "sample",
                rows: 1,
                token: "once",
              };
            if (
              r.action === "apply" &&
              r.token === "once" &&
              r.password === "fake"
            )
              return { written: 1 };
            if (r.action === "query") return { rows: [["1"]], columns: ["id"] };
            return {};
          }
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("演示数据库", { exact: true }).click();
  await page.locator(".tx-tools").getByText("自动提交").click();
  await expect(page.locator(".tx-tools")).toContainText("回滚");
  await page.locator(".play").click();
  await expect
    .poll(() => page.evaluate(() => (window as any).actions))
    .toEqual(["begin", "query"]);
  await page.locator(".monaco-editor .view-lines").first().click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("UPDATE sample SET id=2 WHERE id=1;");
  await page.locator(".play").click();
  await expect(page.locator(".tx-review")).toContainText("预计影响 1 行");
  await page.getByPlaceholder("输入当前数据库密码").fill("fake");
  await page.getByText("继续执行").click();
  await page.locator(".tx-tools").getByText("回滚").click();
  await expect
    .poll(() => page.evaluate(() => (window as any).actions))
    .toEqual(["begin", "query", "preview", "apply", "rollback"]);
  expect(await page.evaluate(() => (window as any).tabs.size)).toBe(1);
});
test("全量 CSV 跨过一万行，单份表头、脱敏及公式保护", async ({ page }) => {
  await page.addInitScript(() => {
    const chunks: string[] = [];
    Object.assign(window, {
      isTauri: true,
      chunks,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, a: any) => {
          if (cmd === "inventory")
            return {
              profiles: [
                {
                  id: "pg",
                  profile: {
                    kind: "postgres",
                    name: "报表测试",
                    database: "main",
                    username: "test",
                    host: "localhost",
                    port: 5432,
                    env: "dev",
                  },
                },
              ],
              drivers: ["postgres"],
            };
          if (cmd === "execute" && a.action === "catalog")
            return { objects: ["sales"], views: [], paging: true };
          if (cmd === "execute" && a.action === "browse") {
            const { page, size } = JSON.parse(a.text);
            return {
              stable: true,
              more: page < 21,
              object: "sales",
              columns: ["id", "name", "token"],
              rows: Array.from({ length: size }, (_, i) => [
                String((page - 1) * size + i),
                "=A1",
                "must-hide",
              ]),
            };
          }
          if (cmd === "csv_stream") {
            if (a.action === "append") chunks.push(a.text);
            if (a.action === "finish") chunks.push("done");
            return "stream";
          }
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("报表测试", { exact: true }).click();
  await page.getByTitle("预览 sales", { exact: true }).click();
  await page.getByTitle("导出 CSV").click();
  await page.getByText("全部匹配 · 分批导出").click();
  await page.getByText("选择文件", { exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).chunks.at(-1)))
    .toBe("done");
  const result = await page.evaluate(() => {
    const rows = (window as any).chunks.slice(0, -1).join("").split("\r\n");
    return [rows.length, rows[0], rows.at(-2)];
  });
  expect(result).toEqual([
    10502,
    '\uFEFF"id","name","token"',
    '"10499","\'=A1","******"',
  ]);
});
