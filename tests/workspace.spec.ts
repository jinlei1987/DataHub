import { test, expect } from "@playwright/test";
import metadata from "../package.json" with { type: "json" };
test("示例库和工作区", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => {
    console.error(e.message);
    errors.push(e.message);
  });
  page.on("console", (msg) => {
    if (msg.type() === "error") console.error(msg.text().slice(0, 160));
  });
  await page.goto("/");
  await page.waitForTimeout(1500);
  await page.screenshot({ path: ".test-results/main.png" });
  await expect(page.locator(".pages")).toContainText("共 96 行");
  await page.getByTitle("下一页").click();
  await expect(page.locator(".pages")).toContainText("第 51");
  await page.getByPlaceholder("筛选结果").fill("青禾");
  await expect(page.locator(".pages")).toContainText("共 12 行");
  const dl = page.waitForEvent("download");
  await page.getByTitle("导出 CSV").click();
  expect((await dl).suggestedFilename()).toContain(".csv");
  await page.locator(".objects button").filter({ hasText: "products" }).click();
  await expect(page.locator(".pages")).toContainText("共 6 行");
  await page.getByTitle("深色模式").click();
  await page.getByTitle("格式化 SQL").click();
  await page.waitForTimeout(500);
  await page.screenshot({ path: ".test-results/dark.png" });

  expect(errors).toEqual([]);
});
test("危险 SQL 只展示拦截提示", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".pages")).toContainText("共 96 行");
  await page.locator(".monaco-editor .view-lines").first().click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("DROP TABLE orders;");
  await page.locator(".play").click();
  await expect(page.getByText("已拦截危险操作")).toBeVisible();
  await expect(page.locator("input[type=password]:visible")).toHaveCount(0);
  await page.getByText("知道了").click();
  await page.getByText("回收站", { exact: true }).click();
  await expect(page.getByText("回收站为空")).toBeVisible();
});
test("Redis 删除要求密码，恢复和永久清除只确认", async ({ page }) => {
  await page.addInitScript(() => {
    const profile = {
      id: "guard",
      profile: {
        kind: "redis",
        database: "0",
        name: "隔离测试",
        host: "127.0.0.1",
        port: 26389,
        username: "",
        env: "prod",
      },
    };
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: Record<string, unknown>) => {
          if (cmd === "inventory")
            return { profiles: [profile], drivers: ["redis"] };
          if (cmd === "execute")
            return args.action === "catalog"
              ? { objects: ["test-key"], version: "Redis" }
              : { columns: ["Key"], rows: [["test-key"]] };
          if (
            cmd === "guarded_delete" &&
            args.password === "test" &&
            args.name === "test-key"
          )
            return;
          if (cmd === "recycle_items")
            return [
              {
                label: "test-key",
                id: "item",
                owner: "guard",
                pending: false,
                created: 1,
                expires: 604801,
              },
            ];
          if (cmd === "resolve_copy" && !("password" in args)) return;
          throw Error("非法请求");
        },
      },
    });
  });
  await page.goto("/");
  await page.getByTitle("隔离测试").click();
  await page.locator(".play").click();
  await page.getByText("删除", { exact: true }).first().click();
  const button = page.getByRole("button", { name: "验证密码并删除" });
  await expect(button).toBeDisabled();
  await page.locator(".ant-modal .ant-btn-default").click();
  await page.locator(".monaco-editor .view-lines").first().click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("DEL test-key");
  await page.locator(".play").click();
  await expect(button).toBeDisabled();
  await page.getByPlaceholder("请输入当前连接的数据库密码").fill("test");
  await page.waitForTimeout(350);
  await page.screenshot({ path: ".test-results/guard.png" });
  await button.click();
  await expect(page.getByText("已移入回收站，保留 7 天")).toBeVisible();
  await page.getByText("回收站", { exact: true }).click();
  for (const op of ["恢复", "永久清除"]) {
    await page.locator(".bin-item button").filter({ hasText: op }).click();
    await expect(page.locator("input[type=password]:visible")).toHaveCount(0);
    await page.getByRole("button", { name: "确认" + op }).click();
    await expect(
      page.getByText(op === "恢复" ? "已恢复到原数据库" : "已永久清除副本"),
    ).toBeVisible();
  }
});

test("侧栏按钮和快捷键保持筛选，状态栏显示版本", async ({ page }) => {
  await page.goto("/");
  const button = page.getByTitle("切换侧边栏 ⌘ B");
  const search = page.getByLabel("搜索连接或对象");
  const main = page.locator("main");
  await expect(page.getByTitle("OpsHub 版本")).toHaveText("v" + metadata.version);
  await search.fill("orders");
  const width = (await main.boundingBox())!.width;
  await button.click();
  await expect(button).toHaveAttribute("aria-expanded", "false");
  await expect(search).toBeHidden();
  await expect(page.locator(".divider.y")).toBeHidden();
  expect((await main.boundingBox())!.width).toBeGreaterThan(width);
  await page.keyboard.press("Meta+b");
  await expect(search).toBeVisible();
  await expect(search).toHaveValue("orders");
  await button.click();
});

test("macOS 全屏时品牌对齐导航，退出全屏后恢复红绿灯留白", async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: "main" } },
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd: string) => {
          if (cmd === "inventory") return { profiles: [], drivers: [] };
          if (cmd === "plugin:window|is_fullscreen") {
            sessionStorage.setItem("lastCheckedHeight", String(innerHeight));
            const state = sessionStorage.getItem("fullscreen");
            if (state === "exiting")
              sessionStorage.setItem("fullscreen", "off");
            return state === "on" || state === "exiting";
          }
          return 1;
        },
      },
    });
  });
  await page.goto("/");
  const logo = page.locator(".top .brand img");
  const left = () => logo.evaluate((el) => el.getBoundingClientRect().left);
  await expect.poll(left).toBe(96);
  await page.setViewportSize({ width: 1512, height: 949 });
  await page.waitForFunction(
    () => sessionStorage.getItem("lastCheckedHeight") === "949",
  );
  expect(await left()).toBe(96);
  await page.evaluate(() => sessionStorage.setItem("fullscreen", "on"));
  await page.setViewportSize({ width: 1512, height: 982 });
  await expect.poll(left).toBe(18);
  await page.reload();
  await expect.poll(left).toBe(18);
  const bounds = (await logo.boundingBox())!;
  const rail = (await page.locator(".space-rail").boundingBox())!;
  expect(bounds.x + bounds.width / 2).toBe(rail.x + rail.width / 2);
  await page.getByTitle("切换侧边栏 ⌘ B").click();
  expect(await left()).toBe(18);
  await page.evaluate(() => sessionStorage.setItem("fullscreen", "exiting"));
  await page.setViewportSize({ width: 1370, height: 850 });
  await expect.poll(left).toBe(96);
});

test("品牌与标签同处顶栏，收起侧栏仍可见，最窄时保留刷新和新建按钮", async ({
  page,
}) => {
  await page.addInitScript(() => localStorage.setItem("sidebar-width", "202"));
  await page.goto("/");
  const heading = page.locator(".side-heading");
  const brand = page.locator(".top .brand");
  const logo = brand.locator("img");
  await expect(heading.locator(".brand")).toHaveCount(0);
  await expect(brand).toHaveText("OpsHub");
  await expect(page.locator(".top .tabs")).toBeVisible();
  await expect(logo).toBeVisible();
  await expect
    .poll(() => logo.evaluate((el) => (el as HTMLImageElement).naturalWidth))
    .toBeGreaterThan(0);
  const bounds = (await heading.boundingBox())!;
  const box = (await brand.boundingBox())!;
  const toggle = (await page.getByTitle("切换侧边栏 ⌘ B").boundingBox())!;
  const tabs = (await page.locator(".tabs").boundingBox())!;
  expect(box.x + box.width).toBeLessThan(toggle.x);
  expect(
    Math.abs(box.y + box.height / 2 - tabs.y - tabs.height / 2),
  ).toBeLessThan(1);
  const work = (await page.locator("main").boundingBox())!;
  expect(Math.abs(tabs.x - work.x)).toBeLessThan(1);
  await expect(
    page.locator(".tabs .spacer[data-tauri-drag-region]"),
  ).toBeVisible();
  const refresh = (await heading.getByTitle("刷新项目资源").boundingBox())!;
  const add = (await heading.getByTitle("添加资源").boundingBox())!;
  expect(refresh.x + refresh.width).toBeLessThanOrEqual(add.x);
  expect(add.x + add.width).toBeLessThanOrEqual(bounds.x + bounds.width);
  await page.getByTitle("深色模式").click();
  await expect(logo).toBeVisible();
  await page.screenshot({ path: ".test-results/sidebar-narrow-dark.png" });
  await page.getByTitle("切换侧边栏 ⌘ B").click();
  await expect(logo).toBeVisible();
  await expect(page.getByTitle("OpsHub 版本")).toBeVisible();
  await page.keyboard.press("Meta+b");
  await expect(logo).toBeVisible();
});

test("金仓默认本机地址，所有数据库连接的用户名和密码都左右并排", async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd: string) =>
          cmd === "inventory"
            ? {
                profiles: [],
                drivers: [],
                ops: {
                  projects: [{ id: "p", name: "测试项目" }],
                  assets: [],
                  links: [],
                },
              }
            : cmd === "driver_list"
              ? { items: [] }
              : 1,
      },
    });
  });
  await page.goto("/");
  await page.locator(".primary").click();
  await page.getByText("人大金仓", { exact: true }).click();
  await expect(page.getByLabel("主机", { exact: true })).toHaveValue(
    "localhost",
  );
  await page.getByText("GBase 8s", { exact: true }).click();
  await expect(page.getByPlaceholder("GBASEDBTSERVER")).toBeVisible();
  await page.screenshot({ path: ".test-results/modal.png" });
  const dialog = page.locator(".ant-modal");
  // 等打开动画结束再依次量取控件，避免比较缩放过程中的不同帧。
  await expect(dialog).toBeVisible();
  await dialog.evaluate(async (el) => {
    await new Promise(requestAnimationFrame);
    await Promise.allSettled(
      el.getAnimations().map((animation) => animation.finished),
    );
  });
  const kinds = dialog.locator(".kinds button");
  await expect(kinds).toHaveCount(9);
  for (const button of await kinds.all()) {
    await button.click();
    const name = (await button.innerText()).trim();
    const fields = dialog.locator(".fields > label");
    const rect = async (i: number) => (await fields.nth(i).boundingBox())!;
    const user = await rect(-2),
      pass = await rect(-1),
      db = await rect(4);
    expect(user.y, name).toBe(pass.y);
    expect(user.x + user.width, name).toBeLessThan(pass.x);
    expect(db.y + db.height, name).toBeLessThan(user.y);
    await expect(fields.nth(-2)).toContainText("用户名");
    await expect(fields.nth(-1).locator("input")).toHaveAttribute(
      "type",
      "password",
    );
    if (["MongoDB", "GBase 8s"].includes(name)) {
      const extra = await rect(5);
      expect(extra.y, name).toBe(db.y);
      expect(extra.x, name).toBe(pass.x);
    } else if (name === "Redis") {
      expect(db.width, name).toBeGreaterThan(user.width + pass.width);
    }
    const driver = dialog.locator(".driver-field");
    if (["Redis", "MongoDB"].includes(name)) {
      await expect(driver).toHaveCount(0);
    } else {
      const pos = (await driver.boundingBox())!;
      expect(pos.y + pos.height, name).toBeLessThan(user.y);
      if (name === "GBase 8s") {
        expect(pos.y, name).toBeGreaterThan(db.y + db.height);
        expect(pos.width, name).toBeGreaterThan(user.width + pass.width);
      } else {
        expect(pos.x, name).toBe(pass.x);
        expect(pos.y, name).toBe(db.y);
        expect(pos.width, name).toBe(db.width);
        const dropdown = (await driver.locator(".ant-select").boundingBox())!;
        const input = (await fields.nth(4).locator("input").boundingBox())!;
        expect(dropdown.y, name).toBe(input.y);
        expect(dropdown.height, name).toBe(input.height);
      }
    }
    if (name === "MySQL")
      await dialog.screenshot({
        path: ".test-results/credentials.png",
        animations: "disabled",
      });
  }
});
