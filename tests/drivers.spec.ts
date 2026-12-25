import { test, expect } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const profile = {
      kind: "mysql",
      name: "订单库",
      host: "127.0.0.1",
      port: 3306,
      env: "prod",
      database: "shop",
      username: "operator",
      server: "",
      tls: false,
    };
    const builtin = {
      id: "",
      name: "MySQL Connector/J",
      driverClass: "com.mysql.cj.jdbc.Driver",
      version: "9.1.0",
    };
    const custom = { ...builtin, id: "a".repeat(64), version: "8.0.33" };
    const items = [builtin];
    let defaultId = "";
    let drop = () => {};
    Object.assign(window, {
      isTauri: true,
      simulateDrop: () => drop(),
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        transformCallback: (cb: () => void) => {
          drop = cb;
          return 1;
        },
        unregisterCallback: () => {},
        invoke: async (cmd: string, args: any) => {
          switch (cmd) {
            case "plugin:event|listen":
              return 1;
            case "plugin:event|unlisten":
              return;
            case "inventory":
              return structuredClone({
                profiles: [{ id: "p", profile, remembered: false }],
                drivers: ["mysql", "mongo", "redis"],
                ops: {
                  projects: [{ id: "p", name: "测试项目" }],
                  assets: [],
                  links: [],
                },
              });
            case "driver_list":
              return structuredClone({
                items:
                  args.kind === "gbase8a" ? items.filter((d) => d.id) : items,
                defaultId,
              });
            case "driver_inspect":
              return {
                token: "fixture",
                info: custom,
                file: args.dropped ? "dropped.jar" : "chosen.jar",
              };
            case "driver_import":
              if (args.token !== "fixture") throw Error();
              items.push(custom);
              return custom.id;
            case "driver_default":
              defaultId = args.id;
              return;
            case "driver_remove":
              if (args.id === custom.id && defaultId !== custom.id) items.pop();
              return;
            case "driver_test":
              if (args.id === custom.id) return { driver: "Connector/J" };
              break;
            case "update_connection":
              if (
                args.id !== "p" ||
                args.password !== "fixture" ||
                args.profile.driverId ||
                args.profile.host !== "localhost"
              )
                throw Error("参数错误");
              Object.assign(profile, args.profile);
              return;
            case "execute":
              if (args.action === "catalog")
                return { objects: [], version: "test" };
          }
          throw Error("未知请求");
        },
      },
    });
  });
  await page.goto("/");
  await expect(page.getByTitle("订单库")).toBeVisible();
});

test("预检、取消、拖入确认、测试、设默认和移除本机版本", async ({ page }) => {
  const selected = page.locator(".driver-field .ant-select-selection-item");
  const create = () =>
    page.getByTitle("新建连接", { exact: true }).first().click();
  const manage = () => page.getByRole("button", { name: "管理驱动" }).click();
  const manager = page.locator(".manager");
  const custom = manager.locator("article").filter({ hasText: "自定义" });
  await create();
  await expect(selected).toHaveText("9.1.0 · 内置");
  await expect(page.getByRole("button", { name: "管理驱动" })).toHaveText(
    "管理",
  );
  await page.locator(".ant-modal").screenshot({
    path: ".test-results/new-connection.png",
    animations: "disabled",
  });
  await selected.click();
  await expect(page.locator(".ant-select-item-option:visible")).toContainText(
    "默认",
  );
  await page.keyboard.press("Escape");
  await expect(page.locator(".ant-select-item-option:visible")).toHaveCount(0);
  await expect(selected).toHaveText("9.1.0 · 内置");
  await selected.click();
  await page.locator(".ant-select-item-option:visible").click();
  await manage();
  await manager.locator(".dropzone").click();
  await expect(manager).toContainText("chosen.jar");
  await manager.getByText("取消导入").click();
  await expect(custom).toHaveCount(0);
  await page.evaluate(() => (window as any).simulateDrop());
  await expect(manager).toContainText("dropped.jar");
  await expect(manager).toContainText("SHA-256");
  await manager.getByText("信任并加载").click();
  await expect(custom).toContainText("8.0.33");
  await custom.getByText("测试加载").click();
  await expect(page.getByText("加载成功 · Connector/J")).toBeVisible();
  await custom.getByText("设为默认").click();
  await expect(custom.locator("strong")).toContainText("默认");
  await expect(custom.getByRole("button", { name: /移\s*除/ })).toBeDisabled();
  await page.screenshot({ path: ".test-results/drivers.png" });
  await custom.getByText("使用此版本").click();
  await expect(selected).toHaveText("8.0.33 · 自定义");
  await page
    .locator(".ant-modal:visible")
    .first()
    .locator(".ant-modal-close")
    .click();
  await expect(selected).toHaveCount(0);
  await create();
  await expect(selected).toHaveText("8.0.33 · 自定义");
  await page
    .locator(".ant-modal:visible")
    .first()
    .locator(".ant-modal-close")
    .click();
  await expect(selected).toHaveCount(0);
  await page.getByTitle("订单库").click({ button: "right" });
  await page
    .locator(".context-actions .ant-menu-item")
    .filter({ hasText: "编辑连接" })
    .click();
  await expect(selected).toContainText("内置");
  await manage();
  await manager.locator("article").first().getByText("设为默认").click();
  await custom.getByRole("button", { name: /移\s*除/ }).click();
  await manager.getByText("确认移除").click();
  await expect(custom).toHaveCount(0);
  await expect(manager.locator("article")).toHaveCount(1);
});

test("原地编辑生产标签的连接，修改目标清空口令并重新验证", async ({ page }) => {
  await page.getByTitle("深色模式").click();
  await page.getByTitle("订单库").click({ button: "right" });
  await page
    .locator(".context-actions .ant-menu-item")
    .filter({ hasText: "编辑连接" })
    .click();
  await expect(page.locator(".driver-field")).toContainText("内置");
  await expect(page.locator(".ant-modal-title")).toHaveText("编辑连接 · MySQL");
  await expect(page.locator(".kinds button")).toHaveCount(0);
  await page.locator(".ant-modal").screenshot({
    path: ".test-results/edit-dark.png",
    animations: "disabled",
  });
  const fields = page.locator(".fields");
  const password = fields.locator("input[type=password]");
  await expect(password).toHaveValue("");
  await fields.getByLabel("连接名称").fill("新订单库");
  await password.fill("fixture");
  await fields.getByLabel("主机").fill("localhost");
  await expect(password).toHaveValue("");
  await page.getByText("保存修改").click();
  await expect(page.locator(".note")).toContainText("请重新输入密码");
  await page.screenshot({ path: ".test-results/edit-connection.png" });
  await password.fill("fixture");
  await page.getByText("保存修改").click();
  await expect(page.getByTitle("新订单库")).toBeVisible();
  await expect(page.getByTitle("订单库", { exact: true })).toHaveCount(0);
});

test("未内置驱动的类型允许导入，也能取消默认并移除最后一个版本", async ({
  page,
}) => {
  await page.getByTitle("新建连接", { exact: true }).first().click();
  await page.getByText("GBase 8a", { exact: true }).click();
  await expect(page.getByText("创建并连接")).toBeDisabled();
  await page.getByRole("button", { name: "管理驱动" }).click();
  const manager = page.locator(".manager");
  await expect(manager).toContainText("尚未安装");
  await manager.locator(".dropzone").click();
  await manager.getByText("信任并加载").click();
  await manager.getByText("设为默认").click();
  await manager.getByText("取消默认").click();
  await manager.getByRole("button", { name: /移\s*除/ }).click();
  await manager.getByText("确认移除").click();
  await expect(manager).toContainText("尚未安装");
  await expect(page.getByText("创建并连接")).toBeDisabled();
});

test("悬停图标可点击，更多与右键均可移除，取消保留本机连接", async ({
  page,
}) => {
  const node = page.getByTitle("订单库", { exact: true });
  const menu = page.locator(".context-actions");
  await node.hover();
  await page.getByTitle("移除连接", { exact: true }).click();
  const modal = page.locator(".ant-modal:visible");
  await expect(modal).toContainText("数据库内容不变");
  await modal.getByRole("button", { name: /取\s*消/ }).click();
  await expect(modal).toHaveCount(0);
  await page.getByRole("button", { name: "订单库 的连接操作" }).click();
  await menu.getByText("移除连接").click();
  await expect(modal).toContainText("移除连接「订单库」");
  await modal.getByRole("button", { name: /取\s*消/ }).click();
  await expect(modal).toHaveCount(0);
  await node.click({ button: "right" });
  await expect(menu.getByText("移除连接")).toBeVisible();
  await page.keyboard.press("Escape");
  await page
    .locator(".node-name")
    .filter({ hasText: "零售示例" })
    .click({ button: "right" });
  await expect(menu.getByText("新建查询")).toBeVisible();
  await expect(menu.getByText("移除连接")).toHaveCount(0);
});

test("复制同一目标先提示，返回保留表单，不会覆盖原连接", async ({ page }) => {
  await page.getByTitle("订单库", { exact: true }).click({ button: "right" });
  await page.locator(".context-actions").getByText("复制连接").click();
  await page.getByText("创建并连接").click();
  await expect(page.getByText("已有相同的连接")).toBeVisible();
  await page.getByText("返回检查").click();
  await expect(page.locator(".fields").getByLabel("连接名称")).toHaveValue(
    "订单库 副本",
  );
  await expect(page.getByTitle("订单库", { exact: true })).toHaveCount(1);
});

test("移除连接只在确认后通知本机，并从列表消失", async ({ page }) => {
  await page.evaluate(() => {
    const api = (window as any).__TAURI_INTERNALS__;
    const invoke = api.invoke;
    const requests: { id: string; remove: boolean }[] = [];
    (window as any).disconnects = requests;
    api.invoke = async (cmd: string, args: any) => {
      if (cmd === "disconnect") {
        requests.push(args);
        return;
      }
      const result = await invoke(cmd, args);
      if (cmd === "inventory" && requests[0]?.remove)
        result.profiles = result.profiles.filter(
          (c: any) => c.id !== requests[0].id,
        );
      return result;
    };
  });
  const row = page.getByTitle("订单库", { exact: true });
  await row.click({ button: "right" });
  await page.locator(".context-actions").getByText("移除连接").click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("已保存的凭据");
  expect(await page.evaluate(() => (window as any).disconnects)).toEqual([]);
  await dialog.getByRole("button", { name: "移除连接", exact: true }).click();
  await expect(row).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).disconnects)).toEqual([
    { id: "p", remove: true },
  ]);
  await expect(
    page.locator(".node-name").filter({ hasText: "零售示例" }),
  ).toBeVisible();
});
