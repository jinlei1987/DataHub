import { test, expect } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const calls: any[] = [];
    const c = {
      id: "design",
      profile: {
        kind: "postgres",
        name: "结构测试",
        env: "dev",
        database: "lab",
        host: "db.example.invalid",
        port: 5432,
      },
    };
    Object.assign(window, {
      isTauri: true,
      calls,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return { profiles: [c], drivers: ["postgres"] };
          if (cmd === "plugin:event|listen") return 1;
          if (cmd === "execute" && args.action === "catalog")
            return {
              objects: ["public.invoice", "public.customer"],
              views: ["public.summary"],
              paging: true,
            };
          if (cmd === "execute" && args.action === "metadata")
            return {
              indexes: [],
              references: [],
              checks: [],
              options: [],
              fields: ["tenant", "customer_id", "amount"].map((name, i) => ({
                name,
                primary: i < 2 && args.text === "public.customer",
                type: i === 2 ? "numeric(12,2)" : "integer",
              })),
            };
          if (cmd === "edit_preview") {
            calls.push(args.change);
            return {
              token: "review",
              sql:
                args.change.design.operation === "create"
                  ? "CREATE TABLE verified_table (...)"
                  : "ALTER TABLE verified_table ADD CONSTRAINT fk_customer FOREIGN KEY (...)",
            };
          }
          if (cmd === "edit_apply" || cmd === "edit_discard") calls.push(cmd);
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("结构测试", { exact: true }).click();
  await expect(page.getByTitle("预览 public.invoice")).toBeVisible();
});
test("新表字段设计，核对后端预览，返回保留草稿，验密提交", async ({ page }) => {
  await page.getByTitle("结构测试", { exact: true }).click({ button: "right" });
  await page.getByText("新建表", { exact: true }).click();
  const form = page.locator(".design-fields");
  await form.getByPlaceholder("表名").fill("shipment");
  await form.getByText("添加字段").click();
  await form.getByLabel("字段名 2").fill("amount");
  await form.getByLabel("类型 2", { exact: true }).selectOption("DECIMAL");
  await form.getByLabel("长度 2").fill("12");
  await form.getByLabel("小数位 2").fill("2");
  await form.getByLabel("注释 2").fill("运费");
  await form.getByLabel("默认值类型 2").selectOption("constant");
  await form.getByLabel("默认值 2", { exact: true }).fill("0");
  await expect(form.locator("pre")).toContainText("DECIMAL(12,2)");
  await page.screenshot({
    path: ".test-results/create-table.png",
    animations: "disabled",
  });
  const submit = form.getByText("预览并保存");
  await submit.click();
  const modal = page.locator(".ant-modal:visible");
  await expect(modal).toContainText("verified_table");
  const apply = modal.getByRole("button", { name: "验证密码并提交" });
  await expect(apply).toBeDisabled();
  await modal.getByText("返回修改").click();
  await expect(modal).toHaveCount(0);
  await expect(form.getByLabel("注释 2")).toHaveValue("运费");
  await submit.click();
  await modal.getByPlaceholder("当前连接密码").fill("test");
  await apply.click();
  await expect(modal).toHaveCount(0);
  const calls = await page.evaluate(() => (window as any).calls);
  expect(calls[0]).toMatchObject({
    kind: "design",
    table: "public.shipment",
    column: "",
    design: {
      operation: "create",
      fields: [
        { name: "id", primary: true, generated: true },
        {
          name: "amount",
          type: "DECIMAL",
          length: 12,
          scale: 2,
          defaultValue: "0",
          comment: "运费",
        },
      ],
    },
  });
  expect(calls[0].sql).toBeUndefined();
  expect(calls.slice(1)).toEqual(["edit_discard", calls[0], "edit_apply"]);
});
test("多列外键只选择真实表并按序映射，取消后不提交", async ({ page }) => {
  await page.getByTitle("预览 public.invoice").click({ button: "right" });
  await page.getByText("新增索引或约束", { exact: true }).click();
  const form = page.locator(".design-fields");
  await form.getByLabel("结构类型").selectOption("外键");
  await form.getByPlaceholder("索引或约束名").fill("fk_customer");
  const ref = form.getByLabel("引用表", { exact: true });
  await expect(ref.locator("option")).toHaveCount(2);
  await ref.selectOption("public.customer");
  await form.getByLabel(/tenant/).check();
  await form.getByLabel(/customer_id/).check();
  await form.getByLabel("引用字段 1").selectOption("tenant");
  await expect(form.getByText("预览并保存")).toBeDisabled();
  await form.getByLabel("引用字段 2").selectOption("customer_id");
  await expect(form.locator("pre")).toContainText("ON DELETE RESTRICT");
  await page.screenshot({
    path: ".test-results/foreign-key.png",
    animations: "disabled",
  });
  await form.getByText("预览并保存").click();
  const modal = page.locator(".ant-modal:visible");
  await modal.getByText("返回修改").click();
  await expect(modal).toHaveCount(0);
  const calls = await page.evaluate(() => (window as any).calls);
  expect(calls).toEqual([
    {
      kind: "design",
      table: "public.invoice",
      column: "fk_customer",
      design: {
        operation: "foreign",
        columns: ["tenant", "customer_id"],
        reference: "public.customer",
        targets: ["tenant", "customer_id"],
      },
    },
    "edit_discard",
  ]);
});
