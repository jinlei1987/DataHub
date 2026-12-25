import { test, expect, type Page } from "@playwright/test";

async function start(page: Page, empty = false) {
  await page.addInitScript((empty) => {
    const projects = empty
      ? []
      : [
          { id: "alpha", name: "甲平台" },
          { id: "beta", name: "乙平台" },
        ];
    const assets = projects.map((p) => ({
      project: p.id,
      name: p.name + "主机",
      id: "ssh-" + p.id,
      kind: "ssh",
      host: "demo.invalid",
      port: 22,
      user: "demo",
      ssh: { mode: "password", fingerprint: "SHA256:demo", remember: true },
      env: "dev",
    }));
    const links: string[][] = [];
    const scope = (id: string) => {
      if (id === "builtin:demo") return "";
      if (!projects.some((p) => p.id === id)) throw Error("未选择项目");
      return id;
    };
    const profiles = [
      {
        id: "old",
        profile: {
          kind: "redis",
          name: "旧缓存",
          host: "localhost",
          port: 6379,
          database: "0",
          env: "dev",
          username: "",
          server: "",
          tls: false,
        },
      },
    ];
    Object.assign(window, {
      isTauri: true,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return structuredClone({
              profiles,
              drivers: ["redis"],
              ops: { projects, assets, links },
            });
          if (cmd === "project_save") {
            projects.push({ id: "created", name: args.name });
            return "created";
          }
          if (cmd === "save_connection") {
            profiles.push({ id: "copy", profile: args.profile });
            links.push(["copy", scope(args.project)]);
            return "copy";
          }
          if (cmd === "ssh_test") {
            scope(args.asset.project);
            return "test";
          }
          if (cmd === "test_connection") {
            scope(args.project);
            return { version: "test" };
          }
          if (cmd === "docker_request") return { containers: [] };
          if (cmd === "execute") return { objects: [] };
          if (cmd === "asset_save") {
            const id = "extra-" + args.asset.kind;
            assets.push({
              ...args.asset,
              project: scope(args.asset.project),
              id,
            });
            return id;
          }
          if (cmd === "ssh_open") return;
          if (cmd === "plugin:event|listen") return 1;
        },
      },
    });
  }, empty);
  await page.goto("/");
  await expect(page.locator(".tree")).toContainText("旧缓存");
}
async function add(page: Page, name: string) {
  await page.getByTitle("添加资源").click();
  const menu = page.locator(".ant-dropdown-menu:visible");
  await expect(menu).toContainText("数据库连接");
  if (name === "SSH 主机") {
    await expect(page.locator(".ant-dropdown:visible")).toHaveCSS(
      "opacity",
      "1",
    );
    await page.screenshot({
      path: ".test-results/resource-menu.png",
      animations: "disabled",
    });
  }
  await menu.getByText(name, { exact: true }).click();
}
test("没有正式项目，数据库加号直接开连接，建项目后保留本地环境和已填内容", async ({
  page,
}) => {
  await start(page, true);
  await page.getByTitle("本地环境新建连接").click();
  await expect(page.locator(".ant-modal-title")).toHaveText("新建连接");
  await expect(page.locator(".fields .ant-select").first()).toContainText(
    "本地环境",
  );
  await page.locator(".kinds").getByText("Redis").click();
  await page.getByLabel("连接名称").fill("新缓存");
  await expect(page.locator(".project-field .ant-select")).toContainText(
    "演示项目",
  );
  await expect(page.locator(".actions .ant-btn-primary")).toBeEnabled();
  await page.locator(".project-field button").click();
  const input = page.getByLabel("项目名称");
  await input.fill("演示项目");
  await input.press("Enter");
  await expect(page.locator(".ant-modal").getByRole("alert")).toContainText(
    "保留",
  );
  await input.fill("首个项目");
  await page.getByLabel("项目密码", { exact: true }).fill("fixture-project");
  await page.getByLabel("确认项目密码").fill("fixture-project");
  await input.press("Enter");
  await expect(page.locator(".project-field")).toContainText("首个项目");
  await expect(page.getByLabel("连接名称")).toHaveValue("新缓存");
  await expect(page.locator(".fields .ant-select").first()).toContainText(
    "本地环境",
  );
  await page.screenshot({
    path: ".test-results/new-connection.png",
    animations: "disabled",
  });
  await page.getByText("创建并连接", { exact: true }).click();
  await expect(page.getByLabel("当前项目")).toHaveValue("created");
  await expect(page.locator(".tree")).toContainText("新缓存");
  await expect(page.locator(".tree")).not.toContainText("旧缓存");
});
test("复制演示项目旧连接默认沿用当前项目，行内新建保留草稿", async ({
  page,
}) => {
  await start(page);
  await page
    .locator(".node-name")
    .filter({ hasText: "旧缓存" })
    .click({ button: "right" });
  await page.getByText("复制连接", { exact: true }).click();
  const field = page.locator(".project-field");
  const save = page.locator(".actions .ant-btn-primary:visible");
  await expect(page.locator(".project-field .ant-select")).toContainText(
    "演示项目",
  );
  await expect(save).toBeEnabled();
  await field.locator(".ant-select").click();
  await expect(page.locator(".ant-select-item-option")).toHaveCount(3);
  await page
    .locator(".ant-select-item-option")
    .filter({ hasText: "甲平台" })
    .click();
  await expect(save).toBeEnabled();
  await field.locator("button").click();
  await page.getByLabel("项目名称").fill("新缓存组");
  await page.getByLabel("项目密码", { exact: true }).fill("fixture-project");
  await page.getByLabel("确认项目密码").fill("fixture-project");
  await page.getByLabel("项目名称").press("Enter");
  await expect(field).toContainText("新缓存组");
  await expect(page.getByLabel("连接名称")).toHaveValue("旧缓存 副本");
  await save.click();
  await expect(page.getByLabel("当前项目")).toHaveValue("created");
  await expect(page.locator(".tree")).toContainText("旧缓存 副本");
});
test("从演示项目添加 SSH 可新建项目，取消保留草稿，提交切换到目标项目", async ({
  page,
}) => {
  await start(page);
  await add(page, "SSH 主机");
  const save = page.locator(".ant-modal:visible .ant-btn-primary");
  await expect(page.locator(".project-field .ant-select")).toContainText(
    "演示项目",
  );
  await expect(save).toBeEnabled();
  await page.getByLabel("资源名称").fill("测试机");
  await page.locator(".project-field button").click();
  await page.getByLabel("项目名称").press("Escape");
  await expect(page.getByLabel("项目名称")).toBeHidden();
  await expect(page.getByLabel("资源名称")).toHaveValue("测试机");
  await page.locator(".project-field .ant-select").click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "乙平台" })
    .click();
  await page.getByLabel("SSH 主机地址").fill("example.invalid");
  await page.getByLabel("SSH 用户名").fill("demo");
  await save.click();
  await expect(page.getByLabel("当前项目")).toHaveValue("beta");
  await expect(page.locator(".tree")).toContainText("测试机");
});
test("Docker 默认选当前项目，切换后清空旧 SSH 并只列目标项目主机", async ({
  page,
}) => {
  await start(page);
  await page.getByLabel("当前项目").selectOption("alpha");
  await add(page, "Docker");
  const field = page.locator(".project-field");
  await expect(field).toContainText("甲平台");
  const host = page.locator(".ops-form .ant-select").last();
  await host.click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "甲平台主机" })
    .click();
  await expect(host).toContainText("甲平台主机");
  await field.locator(".ant-select").click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "乙平台" })
    .click();
  await expect(host).toContainText("本机 Docker");
  await host.click();
  await expect(
    page
      .locator(".ant-select-dropdown:visible")
      .filter({ hasText: "本机 Docker" }),
  ).toContainText("乙平台主机");
  await expect(
    page
      .locator(".ant-select-dropdown:visible")
      .filter({ hasText: "本机 Docker" }),
  ).not.toContainText("甲平台主机");
});

test("首次添加 SSH、Docker 和快捷键都直接打开对应表单", async ({ page }) => {
  await start(page, true);
  for (const name of ["SSH 主机", "Docker"]) {
    await add(page, name);
    await expect(
      page.locator(".ant-modal:visible .ant-modal-title"),
    ).toHaveText("添加" + name);
    await expect(
      page.locator(".ant-modal:visible .ant-btn-primary"),
    ).toBeEnabled();
    await expect(page.locator(".project-field .ant-select")).toContainText(
      "演示项目",
    );
    await page.locator(".ant-modal:visible .ant-modal-close").click();
    await expect(page.locator(".ant-modal-wrap:visible")).toHaveCount(0);
  }
  await page.keyboard.press("Meta+n");
  await expect(page.locator(".ant-modal:visible .ant-modal-title")).toHaveText(
    "新建连接",
  );
});

test("没有自建项目时，演示项目可测试并保存数据库、SSH 和关联 Docker", async ({
  page,
}) => {
  await start(page, true);
  const field = page.locator(".project-field .ant-select");
  const modal = page.locator(".ant-modal:visible");
  const save = modal.locator(".ant-btn-primary");
  await page.getByTitle("本地环境新建连接").click();
  await page.locator(".kinds").getByText("Redis").click();
  await page.getByLabel("连接名称").fill("演示缓存");
  await modal.getByText("测试连接", { exact: true }).click();
  await expect(modal).toContainText("连接成功");
  await save.click();
  await expect(page.locator(".tree")).toContainText("演示缓存");
  await expect(modal).toHaveCount(0);
  await add(page, "SSH 主机");
  await expect(field).toContainText("演示项目");
  await expect(field).not.toHaveClass(/ant-select-disabled/);
  await expect(modal).not.toContainText("暂无项目");
  await modal.locator(".ant-modal-content").screenshot({
    path: ".test-results/demo-project-ssh.png",
    animations: "disabled",
  });
  const geometry = await field.evaluate((el) => {
    const bounds = el.getBoundingClientRect();
    const form = el.closest(".ops-form")!;
    const header = form
      .querySelector(".project-label")!
      .getBoundingClientRect();
    const area = form.getBoundingClientRect();
    return (
      bounds.top > header.bottom &&
      bounds.left === area.left &&
      bounds.right === area.right
    );
  });
  expect(geometry).toBe(true);
  await page.getByLabel("资源名称").fill("演示主机");
  await page.getByLabel("SSH 主机地址").fill("demo.invalid");
  await page.getByLabel("SSH 用户名").fill("demo");
  await modal.getByText("测试连接", { exact: true }).click();
  await expect(modal).toContainText("认证成功");
  await save.click();
  await expect(page.locator(".tree")).toContainText("演示主机");
  await expect(modal).toHaveCount(0);
  await add(page, "Docker");
  await expect(field).toContainText("演示项目");
  await page.getByLabel("资源名称").fill("演示容器");
  await page.locator(".ops-form .ant-select").last().click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "演示主机" })
    .click();
  await save.click();
  await expect(page.locator(".tree")).toContainText("演示容器");
  await expect(page.getByLabel("当前项目").locator("option")).toHaveCount(1);
  await expect(
    page.getByLabel("当前项目").locator("option:checked"),
  ).toHaveText("演示项目");
});

test("数据库 SSH 隧道只显示同项目同环境的主机", async ({ page }) => {
  await start(page);
  await page.getByLabel("当前项目").selectOption("alpha");
  await add(page, "数据库连接");
  const select = page
    .locator(".fields .field-wide")
    .filter({ hasText: "连接方式" })
    .locator(".ant-select");
  await select.click();
  const popup = page.locator(".ant-select-dropdown:visible");
  await expect(popup).toContainText("甲平台主机");
  await expect(popup).not.toContainText("乙平台主机");
  await popup.getByText(/甲平台主机/).click();
  await expect(page.locator(".fields")).toContainText("从 SSH 主机");
  await page.locator(".project-field .ant-select").click();
  await popup.getByText("乙平台", { exact: true }).click();
  await expect(select).toContainText("原 SSH 主机不可用");
});
