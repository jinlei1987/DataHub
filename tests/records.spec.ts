import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const calls: any[] = [];
    Object.assign(window, {
      isTauri: true,
      calls,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [
                {
                  id: "sample",
                  profile: {
                    kind: "mysql",
                    name: "演示连接",
                    host: "db.example.invalid",
                    port: 3306,
                    env: "dev",
                    database: "demo",
                  },
                },
              ],
              drivers: ["mysql"],
            };
          if (cmd === "execute" && args.action === "catalog")
            return { objects: ["test_products"], views: [] };
          if (cmd === "execute") {
            const sorted =
              args.action === "browse" &&
              JSON.parse(args.text).sorts?.[0]?.j === 3;
            const rows = [
              ["41", "红茶", null, "20"],
              ["50", "绿茶", "新茶", "15"],
            ];
            const versions = ["a".repeat(64), "b".repeat(64)];
            return {
              object: "test_products",
              columns: ["id", "name", "note", "quantity"],
              fields: [
                {
                  name: "id",
                  base: "integer",
                  type: "int",
                  primary: true,
                  generated: true,
                },
                {
                  name: "name",
                  base: "varchar",
                  type: "varchar(60)",
                  editable: true,
                },
                {
                  name: "note",
                  base: "text",
                  type: "text",
                  editable: true,
                  nullable: true,
                },
                {
                  name: "quantity",
                  base: "integer",
                  type: "int",
                  editable: true,
                },
              ],
              rows: sorted ? rows.reverse() : rows,
              versions: sorted ? versions.reverse() : versions,
              insertable: ["name", "note", "quantity"],
              design: true,
            };
          }
          if (cmd === "edit_preview") {
            calls.push(JSON.parse(JSON.stringify(args.change)));
            return {
              token: "one",
              sql:
                args.change.kind === "insert"
                  ? "INSERT INTO test_products (name, note, quantity) VALUES (?, ?, ?)"
                  : "DELETE FROM test_products WHERE id = ?",
            };
          }
          if (cmd === "edit_apply") {
            calls.push(args.token);
            return;
          }
          if (cmd === "plugin:event|listen") return 1;
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("演示连接", { exact: true }).click();
  await page.getByTitle("预览 test_products", { exact: true }).click();
  await expect(page.locator(".grid")).toContainText("红茶");
});
test("新增草稿多行粘贴、整批预览、验密和提交", async ({ page }) => {
  const modal = page.locator(".ant-modal:visible");
  await page.locator(".resultbar").getByText("新增", { exact: true }).click();
  await expect(modal.getByLabel("id 1", { exact: true })).toBeDisabled();
  const paste = async (text: string) =>
    modal.getByLabel("name 1", { exact: true }).evaluate((el, t) => {
      const data = new DataTransfer();
      data.setData("text/plain", t);
      el.dispatchEvent(
        new ClipboardEvent("paste", {
          bubbles: true,
          cancelable: true,
          clipboardData: data,
        }),
      );
    }, text);
  await paste("红茶\t优选\t5\n黑茶\t\\N\t错");
  await expect(modal.getByLabel("name 1", { exact: true })).toHaveValue("");
  await expect(modal.getByLabel("name 2", { exact: true })).toHaveCount(0);
  await paste("乌龙\t\t5\n黑茶\t\\N\t7");
  await expect(modal.getByLabel("name 2", { exact: true })).toHaveValue("黑茶");
  await expect(page.locator(".ant-message-error")).toHaveCount(0);
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/insert-rows.png",
  });
  await modal.getByText("预览 SQL").click();
  await expect(modal).toContainText("INSERT INTO");
  expect(await page.evaluate(() => (window as any).calls)).toEqual([
    {
      kind: "insert",
      table: "test_products",
      column: "",
      records: [
        { values: { name: "乌龙", note: "", quantity: "5" } },
        { values: { name: "黑茶", note: null, quantity: "7" } },
      ],
    },
  ]);
  const apply = modal.getByText("验证密码并整批提交");
  await expect(apply.locator("..")).toBeDisabled();
  await modal.getByPlaceholder("当前连接密码").fill("fake");
  await apply.click();
  await expect(modal).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).calls[1])).toBe("one");
});
test("复制行跳过主键，筛选后的删除使用原主键和行版本，取消预览不执行", async ({
  page,
}) => {
  const modal = page.locator(".ant-modal:visible");
  const green = page.locator(".cell-value").filter({ hasText: "绿茶" });
  await green.click({ button: "right" });
  await page.getByText("复制为新记录", { exact: true }).click();
  await expect(modal.getByLabel("name 1", { exact: true })).toHaveValue("绿茶");
  await expect(modal.getByLabel("id 1", { exact: true })).toHaveValue("");
  await modal.locator(".ant-modal-close").click();
  await expect(modal).toHaveCount(0);
  await page.getByLabel("筛选结果").fill("绿茶");
  await green.click({ button: "right" });
  await page.getByText("删除选中记录", { exact: true }).click();
  await expect(modal).not.toContainText("红茶");
  await modal.getByText("核对删除范围").click();
  await expect(modal).toContainText("DELETE FROM");
  await expect(modal).toContainText("绿茶");
  await expect(modal.getByText("验证密码并删除").locator("..")).toBeDisabled();
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/delete-rows.png",
  });
  await modal.getByText("返回修改").click();
  await modal.getByText("放弃草稿").click();
  expect(await page.evaluate(() => (window as any).calls)).toEqual([
    {
      kind: "deleteRows",
      table: "test_products",
      column: "",
      records: [{ values: { id: "50" }, version: "b".repeat(64) }],
    },
  ]);
});

test("按数量排序后多选，删除预览按显示顺序核对两行及各自的版本", async ({
  page,
}) => {
  const modal = page.locator(".ant-modal:visible");
  const cells = page.locator(".cell-value").filter({ hasText: /红茶|绿茶/ });
  await cells.first().click();
  await page.locator(".col-heading").filter({ hasText: "quantity" }).click();
  await expect(cells.first()).toHaveText("绿茶");
  const remove = page.locator(".remove-rows");
  await expect(remove).toBeDisabled();
  await cells.first().click();
  await cells.last().click({ modifiers: ["Shift"] });
  await expect(remove).toContainText("2 行");
  await remove.click();
  await modal.getByText("核对删除范围").click();
  await expect(modal).toContainText("DELETE FROM");
  expect(await page.evaluate(() => (window as any).calls[0].records)).toEqual([
    { values: { id: "50" }, version: "b".repeat(64) },
    { values: { id: "41" }, version: "a".repeat(64) },
  ]);
  await modal.getByPlaceholder("当前连接密码").fill("fake");
  await modal.getByText("验证密码并删除").click();
  await expect(modal).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).calls[1])).toBe("one");
});
test("导入校验行号，映射 CSV 引号和 NULL，只生成草稿", async ({ page }) => {
  await page.locator(".resultbar").getByText("导入", { exact: true }).click();
  const file = page.locator(".import input[type=file]");
  await file.setInputFiles({
    name: "data.json",
    mimeType: "application/json",
    buffer: Buffer.from('[{"name":"a","quantity":"x"}]'),
  });
  await expect(page.locator(".import")).toContainText("第 1 行");
  await file.setInputFiles({
    name: "data.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(
      'quantity,note,name\r\n3,\\N,"茶,水"\r\n4,"","a""b"\r\n',
    ),
  });
  await page.getByText("检查新增草稿").click();
  const modal = page.locator(".ant-modal:visible");
  await expect(modal.getByLabel("name 1", { exact: true })).toHaveValue(
    "茶,水",
  );
  await expect(modal.getByLabel("name 2", { exact: true })).toHaveValue('a"b');
  expect(await page.evaluate(() => (window as any).calls)).toEqual([]);
  await modal.getByText("预览 SQL").click();
  await expect(modal).toContainText("INSERT INTO");
  expect(
    await page.evaluate(() => (window as any).calls[0].records[0].values.note),
  ).toBeNull();
});
test("文件导入 101 行分两批预览，各批独立确认", async ({ page }) => {
  await page.locator(".resultbar").getByText("导入", { exact: true }).click();
  await page
    .locator(".import input[type=file]")
    .setInputFiles({
      name: "rows.csv",
      mimeType: "text/csv",
      buffer: Buffer.from(
        "name,quantity\n" +
          Array.from({ length: 101 }, (_, i) => "r" + i + ",1").join("\n"),
      ),
    });
  await page.getByText("检查新增草稿").click();
  const modal = page.locator(".ant-modal:visible");
  await expect(modal).toContainText("剩余 2 批");
  await modal.getByText("预览 SQL").click();
  await modal.getByPlaceholder("当前连接密码").fill("fake");
  await modal.getByText("验证密码并整批提交").click();
  await expect(modal).toContainText("已提交 100 / 101");
  await expect(modal.getByLabel("name 1", { exact: true })).toHaveValue("r100");
  await modal.getByText("放弃草稿").click();
});
