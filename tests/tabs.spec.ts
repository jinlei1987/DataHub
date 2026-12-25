import { test, expect, type Page } from "@playwright/test";
async function start(page: Page) {
  await page.goto("/");
  await expect(page.locator(".pages")).toContainText("共 96 行");
}
async function menu(page: Page, index: number, label: string) {
  await page.locator(".tab").nth(index).click({ button: "right" });
  const command = page
    .locator(".tab-command:visible")
    .filter({ hasText: label })
    .last();
  // 右键菜单挂载后会先定位再展开，等动画结束再让浏览器实际点击。
  await expect(command).toBeVisible();
  await expect(
    command.locator("xpath=ancestor::div[contains(@class,'ant-dropdown')][1]"),
  ).not.toHaveClass(/ant-slide-up-enter/);
  await command.click();
  await expect(page.locator(".tab-command:visible")).toHaveCount(0);
}
test("右键以点击的标签为准，批量关闭和空工作区", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (err) => errors.push(err.stack ?? err.message));
  await start(page);
  for (let i = 0; i < 4; i++) await page.getByTitle("新建查询 ⌘ T").click();
  await menu(page, 2, "关闭左侧");
  await expect(page.locator(".tab")).toHaveText(["查询 3", "查询 4", "查询 5"]);
  await expect(page.locator(".tab.active")).toHaveText("查询 5");
  await menu(page, 1, "关闭右侧");
  await expect(page.locator(".tab.active")).toHaveText("查询 4");
  await menu(page, 0, "关闭其他");
  await expect(page.locator(".tab")).toHaveText(["查询 3"]);
  await page.getByTitle("标签页操作").click();
  await page
    .locator(".tab-command:visible")
    .filter({ hasText: "关闭全部" })
    .click();
  await expect(page.locator(".tab")).toHaveCount(0);
  await expect(page.getByText("暂无打开的查询")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+t");
  await expect(page.locator(".tab.active")).toHaveText("查询 3");
  await expect(page.locator(".pages")).toHaveCount(0);
  await page.locator(".tab").click({ button: "middle" });
  await expect(page.locator(".tab")).toHaveCount(0);
  await page.locator(".workspace-empty .primary").click();
  await expect(page.locator(".tab")).toHaveCount(1);
  expect(errors).toEqual([]);
});
test("变更提示可取消，重新打开保留编辑文本且不执行", async ({ page }) => {
  await start(page);
  await page.locator(".monaco-editor .view-lines").first().click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("SELECT 168;");
  await page.locator(".tab .close").click();
  await expect(page.getByText("1 个标签有未保存的修改。")).toBeVisible();
  await page.locator(".ant-modal .ant-btn-default").click();
  await expect(page.locator(".tab")).toHaveCount(1);
  await page.getByTitle("新建查询 ⌘ T").click();
  await page.keyboard.press("ControlOrMeta+Shift+w");
  await expect(page.getByText("关闭 2 个标签？")).toBeVisible();
  await page.getByText("确认关闭").click();
  await expect(page.locator(".tab")).toHaveCount(0);
  await page.locator(".workspace-empty button").last().click();
  await page.getByTitle("标签页操作").click();
  await page
    .locator(".tab-command:visible")
    .filter({ hasText: "重新打开" })
    .click();
  await expect(page.locator(".monaco-editor .view-lines")).toContainText("168");
  await expect(page.locator(".pages")).toHaveCount(0);
  await page.locator(".play").click();
  await expect(page.locator(".pages")).toContainText("共 1 行");
});
test("有运行中查询时只确认一次，取消保留任务，确认后停止", async ({ page }) => {
  await page.addInitScript(() => {
    const profile = {
      id: "pg",
      remembered: true,
      profile: {
        kind: "postgres",
        database: "demo",
        name: "查询验证",
        env: "dev",
        host: "localhost",
        port: 5432,
        username: "reader",
      },
    };
    const pool = new Map<string, (e: string) => void>();
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "workspace_snapshot") return null;
          if (cmd === "inventory")
            return { profiles: [profile], drivers: ["postgres"] };
          if (cmd === "execute" && args.action === "catalog")
            return { objects: [], version: "dev" };
          if (cmd === "execute")
            return new Promise((_, reject) => pool.set(args.requestId, reject));
          if (cmd === "cancel") {
            pool.get(args.requestId)?.("已取消查询");
            document.body.dataset.stopped = "true";
            return;
          }
          throw Error("不支持该测试请求");
        },
      },
    });
  });
  await start(page);
  await page.getByTitle("查询验证").click();
  await page.locator(".play").click();
  await expect(page.getByTitle("停止查询")).toBeEnabled();
  await menu(page, 1, "关闭全部");
  await expect(page.getByText("将请求停止 1 个正在运行的查询。")).toBeVisible();
  await page.locator(".ant-modal .ant-btn-default").click();
  await expect(page.locator(".ant-modal-wrap:visible")).toHaveCount(0);
  await expect(page.locator(".tab-command:visible")).toHaveCount(0);
  await expect(page.getByTitle("停止查询")).toBeEnabled();
  await menu(page, 1, "关闭全部");
  await page.getByText("确认关闭").click();
  await expect(page.locator("body")).toHaveAttribute("data-stopped", "true");
  await expect(page.locator(".tab")).toHaveCount(0);
});
