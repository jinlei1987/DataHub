import { test, expect, type Page } from "@playwright/test";
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const calls: any[] = [];
    const assets: any[] = [];
    let version = 0;
    Object.assign(window, {
      isTauri: true,
      calls,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return structuredClone({
              profiles: [],
              drivers: ["mysql", "redis"],
              ops: {
                assets,
                projects: [{ id: "x", name: "堡垒机测试" }],
                links: [],
              },
            });
          if (cmd === "driver_list")
            return { defaultId: "", items: [{ id: "", version: "9.1.0" }] };
          if (cmd === "bastion_sessions") {
            version++;
            if (version === 1)
              throw "请在堡垒机打开对应设备的服务，再重试连接。";
            return [
              {
                localPort: (window as any).newPort || 50002,
                binding: {
                  gateway: "demo.invalid",
                  asset: "db.invalid",
                  source: args.source,
                  service: args.kind,
                  servicePort: 3306,
                  targetId: "target",
                  session: String(version),
                },
              },
            ];
          }
          if (cmd === "test_connection") {
            calls.push(args.profile);
            return { version: "demo" };
          }
          if (cmd === "asset_save") {
            calls.push(args.asset);
            assets.push({ ...JSON.parse(JSON.stringify(args.asset)), id: "s" });
            return "s";
          }
          if (cmd === "plugin:event|listen") return 1;
        },
      },
    });
  });
  await page.goto("/");
});
async function selectService(page: Page) {
  const modal = page.locator(".ant-modal:visible");
  await modal.getByText("通过堡垒机", { exact: true }).click();
  await expect(modal.getByRole("alert").first()).toContainText("打开对应设备");
  await modal.getByTitle("重新识别端口").click();
  await modal.locator(".bastion-line .ant-select").last().click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "db.invalid" })
    .click();
  await expect(modal.locator(".bastion-fields")).toContainText("db.invalid");
}
test("自动识别转发，端口变化后只持久化服务身份", async ({ page }) => {
  await page.getByTitle("新建连接", { exact: true }).click();
  await selectService(page);
  const modal = page.locator(".ant-modal:visible");
  await expect(modal.locator(".ant-input-number")).toHaveCount(0);
  await expect(modal.locator(".bastion-fields")).toContainText("127.0.0.1");
  await expect(modal.locator(".bastion-fields")).toContainText("50002");
  await page.evaluate(() => {
    (window as any).newPort = 50003;
  });
  const button = modal.getByTitle("重新识别端口");
  await button.click();
  await expect(modal.locator(".bastion-fields")).toContainText("50003");
  const box = await button.boundingBox(),
    icon = await button.locator("svg").boundingBox();
  expect(icon!.y).toBeGreaterThanOrEqual(box!.y);
  expect(icon!.y + icon!.height).toBeLessThanOrEqual(box!.y + box!.height);
  await modal.getByText("测试连接", { exact: true }).click();
  await expect(modal).toContainText("连接成功");
  const data = await page.evaluate(() => (window as any).calls[0]);
  expect(data).toMatchObject({
    host: "127.0.0.1",
    port: 0,
    bastion: { targetId: "target" },
  });
  expect(JSON.stringify(data)).not.toContain("5000");
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/bastion.png",
  });
  await modal.getByText("通过堡垒机", { exact: true }).click();
  await expect(modal.locator(".ant-input-number input")).toHaveValue("3306");
});
test("SSH 选择会话，Docker 只列同环境堡垒机主机", async ({ page }) => {
  await page.getByLabel("当前项目").selectOption("x");
  await page.getByRole("button", { name: "添加SSH 主机" }).first().click();
  await selectService(page);
  await page.getByLabel("资源名称").fill("演示跳板");
  await page.getByLabel("SSH 用户名").fill("demo");
  await page.locator(".ant-modal .ant-btn-primary").click();
  await expect(page.locator(".ant-modal-wrap:visible")).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).calls[0])).toMatchObject({
    kind: "ssh",
    port: 0,
    host: "127.0.0.1",
    bastion: { targetId: "target" },
  });
  await page.getByLabel("当前项目").selectOption("");
  await page.getByLabel("当前项目").selectOption("x");
  await page.getByRole("button", { name: "添加Docker" }).first().click();
  await page.getByText("通过堡垒机", { exact: true }).click();
  await page.locator(".ant-modal .ant-select").last().click();
  await expect(page.locator(".ant-select-item-option:visible")).toHaveText([
    "演示跳板 · db.invalid",
  ]);
});
test("模型地址固定回环，只编辑路径", async ({ page }) => {
  await page
    .getByRole("navigation", { name: "主导航" })
    .getByRole("button", { name: "AI 中心", exact: true })
    .click();
  await page.getByRole("button", { name: "添加模型 API" }).click();
  await selectService(page);
  await page.getByLabel("资源名称").fill("模型");
  await page.getByLabel("接口路径").fill("api/v1");
  await page.locator(".ant-modal .ant-btn-primary").click();
  await expect(page.locator(".ant-modal-wrap:visible")).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).calls[0])).toMatchObject({
    kind: "model",
    endpoint: "http://127.0.0.1/api/v1",
    bastion: { targetId: "target" },
  });
});
