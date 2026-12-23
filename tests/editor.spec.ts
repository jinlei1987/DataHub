import { test, expect } from "@playwright/test";
test("连接、表、表头和单元格右键菜单，筛选后修改正确的行", async ({ page }) => {
  await page.addInitScript(() => {
    const profile = {
      kind: "postgres",
      database: "shop",
      name: "演示测试库",
      port: 5432,
      username: "developer",
      host: "127.0.0.1",
      env: "prod",
    };
    let label: string | null = "绿茶";
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [{ id: "pg", remembered: true, profile }],
              drivers: ["postgres"],
            };
          if (cmd === "execute" && args.action === "catalog")
            return { objects: ["public.orders"], version: "dev" };
          if (cmd === "execute")
            return {
              object: "public.orders",
              columns: ["id", "label", "pwd"],
              originals: ["id", "label", "password"],
              comments: ["编号", "商品名称", ""],
              fields: [
                { name: "id", type: "integer", primary: true },
                {
                  name: "label",
                  type: "text",
                  comment: "商品名称",
                  nullable: true,
                  editable: true,
                },
                { name: "password", type: "text" },
              ],
              rows: [
                ["1", "红茶", "masked-value"],
                ["2", label, "masked-value"],
              ],
              design: true,
              versions: ["a", "b"],
            };
          if (
            cmd === "edit_preview" &&
            args.change.version === "b" &&
            args.change.keys.id === "2" &&
            args.change.value === null
          )
            return {
              sql: 'UPDATE "public"."orders" SET "label" = ? WHERE "id" = ?',
              old: label,
              token: "one",
            };
          if (
            cmd === "edit_apply" &&
            args.password === "sample" &&
            args.token === "one" &&
            Object.keys(args).length === 2
          ) {
            label = null;
            return;
          }
          if (cmd === "disconnect") return;
          throw Error("测试参数不符");
        },
      },
    });
  });
  await page.goto("/");
  const right = { button: "right" as const };
  const menu = (name: string) =>
    page.locator(".context-actions .ant-menu-item").filter({ hasText: name });
  const db = page.getByTitle("演示测试库", { exact: true });
  await db.click(right);
  await expect(menu("断开")).toHaveClass(/disabled/);
  await menu("新建查询").click();
  await page.getByTitle("预览 public.orders").click(right);
  await menu("设计表").click();
  await expect(page.getByText("新增字段")).toBeVisible();
  await page.getByText("编辑注释").nth(1).click();
  await expect(page.getByPlaceholder("新值")).toHaveValue("商品名称");
  await page.locator(".ant-modal-close").click();
  await page.locator(".resultbar button").first().click();
  const head = page.locator(".col-heading").filter({ hasText: "label" });
  await expect(head).toContainText("商品名称");
  await expect(page.locator(".grid")).not.toContainText("masked-value");
  await head.click(right);
  await menu("隐藏注释").click();
  await expect(head).not.toContainText("商品名称");
  await page.getByTitle("显示字段注释").click();
  await page.getByLabel("筛选结果").fill("绿茶");
  const tea = page.locator(".cell-value").filter({ hasText: "绿茶" });
  await tea.dblclick();
  await expect(page.getByPlaceholder("新值")).toHaveValue("绿茶");
  await page.locator(".ant-modal-close").click();
  await page.locator(".ant-modal").waitFor({ state: "hidden" });
  await tea.click(right);
  await page.screenshot({ path: ".test-results/context-menu.png" });
  await menu("设为 NULL").click();
  await page.getByText("预览 SQL").click();
  await expect(page.getByText(/UPDATE "public"/)).toBeVisible();
  const confirm = page.getByText("验证密码并提交");
  await expect(confirm.locator("..")).toBeDisabled();
  await page.getByPlaceholder("当前连接密码").fill("sample");
  await confirm.click();
  await expect(page.locator(".grid .null")).toHaveText("NULL");
  await db.click(right);
  await menu("断开").click();
  await expect(page.getByTitle("预览 public.orders")).toHaveCount(0);
});
