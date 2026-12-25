import { test, expect } from "@playwright/test";
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const chunks: string[] = [],
      calls: string[] = [];
    Object.assign(window, {
      chunks,
      calls,
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, a: any) => {
          if (cmd === "inventory")
            return {
              profiles: ["甲", "乙"].map((id) => ({
                id,
                profile: {
                  name: id + "库",
                  host: "localhost",
                  database: "sample",
                  kind: "postgres",
                  env: "dev",
                  username: "tester",
                  port: 5432,
                },
              })),
              drivers: ["postgres"],
              unlocked: [""],
            };
          if (cmd === "execute" && a.action === "catalog")
            return {
              objects: ["sales"],
              views: [],
              paging: true,
              version: "test",
            };
          if (cmd === "workspace_snapshot") {
            if (a.content === null) return sessionStorage.getItem("fixture");
            sessionStorage.setItem("fixture", a.content);
            return;
          }
          if (cmd === "sql_session") {
            const action = a.request.action;
            calls.push(action);
            const start =
              action === "stream"
                ? 0
                : calls.filter((x) => x === "next").length * 500;
            return {
              columns: ["id", "token"],
              rows: Array.from({ length: start === 1000 ? 1 : 500 }, (_, i) => [
                String(start + i),
                "sensitive",
              ]),
              more: start < 1000,
            };
          }
          if (cmd === "csv_stream") {
            if (a.action === "append") chunks.push(a.text);
            if (a.action === "finish") chunks.push("done");
            return "fixture";
          }
          if (cmd === "execute" && a.action === "browse")
            return {
              stable: true,
              object: "sales",
              columns: ["id", "title"],
              fields: [
                { name: "id", type: "int", primary: true },
                { name: "title", type: "text", editable: true },
              ],
              versions: ["a".repeat(64)],
              rows: [["1", a.id]],
            };
          if (cmd === "edit_preview") {
            calls.push(a.change.kind);
            return { token: "test", sql: "UPDATE sales", old: ["乙"] };
          }
          if (cmd === "edit_apply") calls.push("write");
        },
      },
    });
  });
  await page.goto("/");
});
test("点击不置顶，拖动后重启保持，恢复草稿不执行", async ({ page }) => {
  const a = page.getByTitle("甲库", { exact: true }),
    b = page.getByTitle("乙库", { exact: true });
  const order = () =>
    page
      .locator(".node-name")
      .evaluateAll((nodes) =>
        nodes.map((n) => n.title).filter((t) => t === "甲库" || t === "乙库"),
      );
  await b.click();
  expect(await order()).toEqual(["甲库", "乙库"]);
  await b.dragTo(a);
  await expect.poll(order).toEqual(["乙库", "甲库"]);
  await expect
    .poll(() => page.evaluate(() => sessionStorage.getItem("fixture")))
    .toContain("乙库");
  await page.reload();
  await expect.poll(order).toEqual(["乙库", "甲库"]);
  await expect(page.locator(".picker")).toContainText("乙库");
  expect(await page.evaluate(() => (window as any).calls)).toEqual([]);
});
test("连续读到第 501 行后完整导出，不重跑也不跳行", async ({ page }) => {
  await page.getByTitle("甲库", { exact: true }).click();
  await page
    .getByRole("button", { name: /^运行 / })
    .first()
    .click();
  await expect(page.getByText("继续加载", { exact: true })).toBeVisible();
  await page.getByLabel("每页行数").selectOption("500");
  await page.getByTitle("下一页", { exact: true }).click();
  await expect(page.locator("footer.pages")).toContainText("501");
  await page.getByTitle("导出 CSV").click();
  await page.getByText("完整查询结果 · 分批导出").click();
  await page.getByText("选择文件", { exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).chunks.at(-1)))
    .toBe("done");
  expect(await page.evaluate(() => (window as any).calls)).toEqual([
    "stream",
    "next",
    "next",
  ]);
  const lines = (
    await page.evaluate(() => (window as any).chunks.slice(0, -1).join(""))
  )
    .trim()
    .split("\r\n");
  expect(lines.slice(1)).toEqual(
    Array.from({ length: 1001 }, (_, i) => '"' + i + '","******"'),
  );
});
test("跨库按主键对比只在选中后预览，取消无写入", async ({ page }) => {
  await page.getByTitle("乙库", { exact: true }).click();
  await page.getByTitle("甲库", { exact: true }).click();
  await page.getByText("数据传输", { exact: true }).first().click();
  for (const input of ["源表", "目标表"]) {
    await page.getByLabel(input, { exact: true }).click({ force: true });
    await page.getByLabel(input, { exact: true }).press("Enter");
  }
  await page.getByText("按主键对比数据", { exact: true }).click();
  await page.locator(".changes input").first().check();
  await page.getByText("预览 SQL", { exact: true }).last().click();
  await expect(page.getByText("UPDATE sales", { exact: true })).toBeVisible();
  await page
    .getByRole("button", { name: /^返\s*回$/ })
    .last()
    .click();
  expect(await page.evaluate(() => (window as any).calls)).toEqual(["batch"]);
});

test("超时显示原因，重试成功清除失败提示", async ({ page }) => {
  await page.evaluate(() => {
    const api = (window as any).__TAURI_INTERNALS__;
    const invoke = api.invoke;
    let first = true;
    api.invoke = async (cmd: string, args: any) => {
      if (cmd === "sql_session" && first) {
        first = false;
        throw "请求超时，请检查数据库和网络";
      }
      return invoke(cmd, args);
    };
  });
  const row = page.getByTitle("甲库", { exact: true });
  await row.click();
  const run = page.getByRole("button", { name: /^运行 / }).first();
  await run.click();
  await expect(row).toContainText("请求超时");
  await run.click();
  await expect(page.getByText("继续加载", { exact: true })).toBeVisible();
  await expect(row).not.toContainText("请求超时");
});
