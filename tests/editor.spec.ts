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
    const calls: string[] = [];
    Object.assign(window, {
      tableRequests: calls,
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [{ id: "pg", remembered: true, profile }],
              drivers: ["postgres"],
            };
          if (cmd === "execute" && args.action === "catalog")
            return { objects: ["public.orders"], views: [], version: "dev" };
          if (cmd === "execute" && args.action === "diagnostic")
            return {
              rows:
                args.text === "sessions"
                  ? [["17", "demo", "active", "IO", "5", "SELECT"]]
                  : [["17", "20", "demo", "3"]],
            };
          if (cmd === "execute") {
            calls.push(args.action);
            if (args.action === "describe" && args.text !== "public.orders")
              throw Error("设计表只能传对象名");
            const result = {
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
            if (args.action === "describe")
              return {
                object: result.object,
                fields: result.fields,
                types: ["VARCHAR", "TEXT", "INTEGER"],
                schemaVersion: "version",
                definitions: result.fields.map((f, i) => ({
                  ...f,
                  type: f.type.toUpperCase(),
                  suffix: "",
                  length: null,
                  scale: null,
                  locked: i === 2 ? "敏感字段只读" : "",
                  defaultMode: "none",
                  defaultValue: "",
                  comment: f.comment ?? "",
                })),
                design: true,
                rows: [],
                columns: [],
              };
            return result;
          }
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
  await page.getByText("数据库诊断", { exact: true }).click();
  await expect(page.locator(".diagnostic tbody")).toContainText("active");
  await page.getByText("锁等待", { exact: true }).click();
  await expect(page.locator(".diagnostic tbody")).toContainText("20");
  await page.locator(".ant-drawer-close").click();
  await page.locator(".diagnostic").waitFor({ state: "hidden" });
  await page.getByTitle("预览 public.orders").click(right);
  await menu("设计表").click();
  await expect(page.getByText("新增字段")).toBeVisible();
  const requests = () => page.evaluate(() => (window as any).tableRequests);
  const noEditor = async () => {
    await expect(
      page.locator(".monaco-editor, .toolbar, .divider.x, .picker"),
    ).toHaveCount(0);
    await expect(page.getByText("结果集", { exact: true })).toHaveCount(0);
  };
  await noEditor();
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(page.locator(".structure tbody tr")).toHaveCount(3);
  expect(await requests()).toEqual(["describe"]);
  await page.getByLabel("搜索字段").fill("商品");
  await expect(page.locator(".structure tbody tr")).toHaveCount(1);
  await expect(page.getByLabel("注释 2")).toHaveValue("商品名称");
  await page.getByLabel("注释 2").fill("商品标题");
  await page.getByText("打开数据").click();
  await noEditor();
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(page.locator(".grid")).toBeVisible();
  expect(await requests()).toEqual(["describe", "query"]);
  await page.locator(".resultbar").getByText("设计表").click();
  await expect(page.locator(".designer")).toBeVisible();
  await expect(page.getByLabel("搜索字段")).toHaveValue("商品");
  await expect(page.getByLabel("注释 2")).toHaveValue("商品标题");
  await page.getByLabel("注释 2").fill("商品名称");
  await page.getByLabel("搜索字段").fill("");
  await expect(page.getByLabel("注释 3")).toBeDisabled();
  await expect(page.locator(".tab")).toHaveCount(4);
  await page.getByText("打开数据").click();
  expect(await requests()).toEqual(["describe", "query"]);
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
  await page.locator(".edit-form").getByText("JSON").click();
  await expect(page.locator(".edit-form")).toContainText("JSON 格式无效");
  await page.getByPlaceholder("新值").fill('{"id":9007199254740993}');
  await page.locator(".edit-form").getByText("格式化").click();
  await expect(page.getByPlaceholder("新值")).toHaveValue(/9007199254740993/);
  await page.getByText("对比修改", { exact: true }).click();
  await expect(page.locator(".cell-diff")).toBeVisible();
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
  // 等待保存弹窗退场，避免遮罩层拦截侧栏的右键。
  await expect(page.locator(".ant-modal-wrap:visible")).toHaveCount(0);
  await db.click(right);
  await menu("断开").click();
  await expect(page.getByTitle("预览 public.orders")).toHaveCount(0);
});

test("MySQL 设计表全高、只查结构，刷新和重新打开时不执行 SQL", async ({
  page,
}) => {
  await page.addInitScript(() => {
    const profile = {
      kind: "mysql",
      database: "retail",
      name: "本地商城",
      port: 3306,
      username: "local",
      host: "localhost",
      env: "local",
    };
    const fields = [
      ["id", "bigint unsigned", "订单主键"],
      ["order_no", "varchar(32)", "订单编号"],
      ["customer_id", "bigint unsigned", "客户编号"],
      ["status", "tinyint(1)", "订单状态"],
      ["region", "varchar(64)", "地区"],
      ["amount", "decimal(18,2)", "订单金额"],
      ["discount", "decimal(18,2)", "优惠金额"],
      ["payment_method", "varchar(32)", "支付方式"],
      ["ordered_at", "datetime", "下单时间"],
      ["paid_at", "datetime", "付款时间"],
      ["shipping_address", "varchar(255)", "收货地址"],
      ["remark", "varchar(500)", "订单备注"],
      ["created_at", "datetime", "创建时间"],
      ["updated_at", "datetime", "更新时间"],
    ].map(([name, type, comment], i) => ({
      name,
      type,
      comment,
      primary: i === 0,
      nullable: [4, 7, 9, 10, 11].includes(i),
    }));
    const definitions = fields.map((f, i) => ({
      ...f,
      type: f.type.split(/[ (]/)[0].toUpperCase(),
      length:
        f.type.startsWith("varchar") || f.type.startsWith("decimal")
          ? Number(f.type.match(/[0-9]+/)![0])
          : null,
      scale: f.type.startsWith("decimal") ? 2 : null,
      suffix: f.type.includes("unsigned") ? " UNSIGNED" : "",
      defaultMode: i === 12 ? "now" : "none",
      defaultValue: i === 12 ? "CURRENT_TIMESTAMP" : "",
      locked: "",
    }));
    let pending: any[] = [];
    const calls: string[] = [];
    Object.assign(window, {
      isTauri: true,
      tableRequests: calls,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [{ id: "local", profile, remembered: false }],
              drivers: ["mysql"],
            };
          if (cmd === "execute" && args.action === "catalog")
            return {
              views: [],
              objects: [
                "customers",
                "sales_orders",
                "order_items",
                "payments",
                "products",
                "shipments",
                "stores",
              ],
              version: "MySQL",
            };
          if (
            cmd === "edit_preview" &&
            args.change.kind === "schema" &&
            args.change.version === "v1" &&
            args.change.table === "sales_orders"
          ) {
            pending = args.change.edits;
            if (
              pending.length !== 3 ||
              pending[0].name !== "order_code" ||
              pending[0].length !== 80 ||
              pending[0].comment !== "平台订单号" ||
              pending[1].type !== "INT" ||
              pending[2].scale !== 3 ||
              pending[2].nullable !== true ||
              pending[2].defaultValue !== "0.00"
            )
              throw Error("变更集合错误");
            return {
              token: "design-preview",
              sql: "ALTER TABLE sales_orders CHANGE COLUMN order_no order_code VARCHAR(80) NOT NULL COMMENT '平台订单号', CHANGE COLUMN status status INT NOT NULL, CHANGE COLUMN amount amount DECIMAL(18,3) NULL DEFAULT 0.00",
            };
          }
          if (
            cmd === "edit_apply" &&
            args.token === "design-preview" &&
            args.password === "sample"
          ) {
            for (const edit of pending)
              Object.assign(
                definitions.find((f) => f.name === edit.original)!,
                edit,
              );
            return;
          }
          if (cmd === "execute") {
            calls.push(args.action);
            if (args.action !== "describe" || args.text !== "sales_orders")
              throw Error("禁止读业务行");
            return {
              object: "sales_orders",
              definitions: structuredClone(definitions),
              schemaVersion: "v1",
              types: [
                "INT",
                "TINYINT",
                "BIGINT",
                "VARCHAR",
                "TEXT",
                "DECIMAL",
                "DATETIME",
              ],
              fields,
              columns: [],
              rows: [],
              design: true,
            };
          }
          throw Error("未知请求");
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("本地商城", { exact: true }).click();
  await page.locator(".monaco-editor .view-lines").first().click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("SELECT 12345;");
  const orders = page.getByTitle("预览 sales_orders", { exact: true });
  await orders.click({ button: "right" });
  await page
    .locator(".context-actions .ant-menu-item")
    .filter({ hasText: "设计表" })
    .click();
  await expect(page.locator(".structure tbody tr")).toHaveCount(14);
  await expect(page.locator(".toolbar, .region, .results")).toHaveCount(0);
  await page.locator(".structure tbody tr").nth(1).click();
  await page.getByTitle("刷新表结构").click();
  await expect(page.locator(".structure tbody tr")).toHaveCount(14);
  await page.screenshot({
    path: ".test-results/design-light.png",
    animations: "disabled",
  });
  await page.getByTitle("深色模式").click();
  await page.screenshot({
    path: ".test-results/design-dark.png",
    animations: "disabled",
  });
  const field = (name: string) => page.getByLabel(name, { exact: true });
  await expect(field("允许空 1")).toBeDisabled();
  await field("字段名 2").fill("order_code");
  await field("长度或精度 2").fill("80");
  await field("注释 2").fill("平台订单号");
  await field("类型 4").selectOption("INT");
  await field("小数位 6").fill("3");
  await field("允许空 6").check();
  await field("默认值类型 6").selectOption("constant");
  await field("默认值 6").fill("0.00");
  await expect(page.locator(".tab.active .edited")).toBeVisible();
  await page.getByTitle("刷新表结构").click();
  await expect(page.getByText("放弃未保存的修改并刷新？")).toBeVisible();
  await page.locator(".ant-modal-confirm .ant-btn-default").click();
  await page.locator(".ant-modal").waitFor({ state: "hidden" });
  await page.screenshot({
    path: ".test-results/field-changes.png",
    animations: "disabled",
  });
  await page.keyboard.press("ControlOrMeta+s");
  await expect(page.getByText(/ALTER TABLE sales_orders/)).toBeVisible();
  await expect(page.locator(".ant-modal")).toHaveCSS("opacity", "1");
  await expect(page.locator(".ant-modal-mask")).toHaveCSS("opacity", "1");
  await expect(page.locator(".ant-modal .ant-btn-primary")).toBeDisabled();
  await page.screenshot({
    path: ".test-results/field-preview.png",
    animations: "disabled",
  });
  await page.getByPlaceholder("当前连接密码").fill("sample");
  await page.getByText("验证密码并提交").click();
  await expect(field("字段名 2")).toHaveValue("order_code");
  await expect(page.locator(".tab.active .edited")).toHaveCount(0);
  await page.locator(".ant-modal").waitFor({ state: "hidden" });
  await page.locator(".tab.active .close").click();
  await expect(page.locator(".monaco-editor .view-lines")).toContainText(
    "12345",
  );
  await page.keyboard.press("ControlOrMeta+Shift+t");
  await expect(page.getByText("加载表结构")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Enter");
  expect(await page.evaluate(() => (window as any).tableRequests)).toEqual([
    "describe",
    "describe",
    "describe",
  ]);
  await page.getByText("加载表结构").click();
  await expect(page.locator(".structure tbody tr")).toHaveCount(14);
  await page.setViewportSize({ width: 1000, height: 660 });
  const tools = page.locator(".design-tools");
  expect(await tools.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(
    true,
  );
});
