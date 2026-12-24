import { test, expect } from "@playwright/test";
test("跨环境传输预检及确认，深浅色模式", async ({ page }) => {
  await page.addInitScript(() => {
    const profiles = ["mysql", "postgres"].map((kind, i) => ({
      id: kind,
      remembered: true,
      profile: {
        kind,
        database: "shop",
        name: i ? "分析库" : "订单库",
        port: i ? 5432 : 3306,
        username: "developer",
        host: "127.0.0.1",
        env: i ? "prod" : "local",
      },
    }));
    const fields = [
      { name: "id", type: "INT" },
      { name: "label", type: "VARCHAR" },
    ];
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return { profiles, drivers: ["mysql", "postgres"] };
          if (cmd === "execute" && args.action === "catalog")
            return {
              views: [],
              objects: [
                args.id === "mysql" ? "orders" : "public.archived_orders",
              ],
              version: "dev",
            };
          if (cmd === "transfer_preview") {
            if (
              args.request.sourceTable !== "orders" ||
              args.request.destinationTable !== "public.archived_orders" ||
              args.request.destination !== "postgres"
            )
              throw Error("方向错误");
            return {
              token: "fixture",
              count: 601,
              columns: fields,
              mapping: fields,
            };
          }
          if (
            cmd === "transfer_apply" &&
            args.token === "fixture" &&
            args.password === "sample" &&
            Object.keys(args).length === 2
          )
            return { written: 601 };
          throw Error("无效操作");
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("分析库").click();
  await page.getByTitle("订单库").click();
  await page.getByText("数据传输", { exact: true }).click();
  await expect(page.getByRole("button", { name: "预检数据" })).toBeDisabled();
  await expect(
    page.locator(".endpoint small").filter({ hasText: "本地环境" }),
  ).toHaveCount(1);
  await expect(
    page.locator(".endpoint small").filter({ hasText: "生产环境" }),
  ).toHaveCount(1);
  const table = page.locator(".endpoint .ant-select");
  await table.nth(1).click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "orders" })
    .click();
  await table.nth(3).click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "public.archived_orders" })
    .click();
  await page.getByText("预检数据").click();
  const apply = page.getByRole("button", { name: "确认追加 601 行" });
  await expect(apply).toBeDisabled();
  await page.screenshot({ path: ".test-results/transfer.png" });
  await page.getByPlaceholder("目标数据库密码").fill("sample");
  await apply.click();
  await expect(page.getByText("成功追加 601 行")).toBeVisible();
  await page.locator(".ant-modal-footer button").first().click();
  await page.getByTitle("深色模式").click();
  await page.getByText("数据传输", { exact: true }).click();
  await expect(page.getByText("预检数据")).toBeVisible();
  await page.waitForTimeout(330);
  await page.screenshot({ path: ".test-results/transfer-dark.png" });
});
