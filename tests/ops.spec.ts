import { test, expect } from "@playwright/test";
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const projects = [{ id: "project", name: "示例商城" }];
    const assets: any[] = [
      {
        id: "s",
        name: "应用主机",
        kind: "ssh",
        env: "dev",
        project: "project",
        host: "demo.invalid",
        user: "demo",
        port: 22,
      },
      {
        id: "d",
        name: "本机引擎",
        kind: "docker",
        env: "local",
        project: "project",
        via: "",
      },
      {
        id: "m",
        name: "模型服务",
        kind: "model",
        env: "dev",
        project: "project",
        provider: "ollama",
        model: "",
        endpoint: "http://localhost:11434",
      },
    ];
    const links: any[] = [];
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
            return structuredClone({
              profiles: [
                {
                  id: "db",
                  profile: {
                    kind: "postgres",
                    name: "示例订单库",
                    env: "dev",
                    database: "demo",
                  },
                },
              ],
              drivers: [],
              ops: { projects, assets, links },
            });
          if (cmd === "project_save") {
            projects.push({ id: "new", name: args.name });
            return "new";
          }
          if (cmd === "project_link") {
            links.push([args.connection, args.project]);
            return;
          }
          if (cmd === "asset_save") {
            assets.push({ ...args.asset, id: "extra" });
            return "extra";
          }
          if (cmd === "ssh_open") {
            args.output.onmessage(
              Array.from(new TextEncoder().encode("demo ssh")),
            );
            return;
          }
          if (cmd === "docker_request") {
            calls.push({ cmd, ...args });
            if (args.action === "list")
              return {
                containers: [
                  {
                    id: "a".repeat(64),
                    compose: "example",
                    name: "demo-api",
                    state: "running",
                    image: "example:1",
                    status: "Up",
                  },
                ],
              };
            if (args.action === "logs")
              return { logs: "service ready\\npassword=hidden" };
            if (args.action === "stats")
              return { CPUPerc: "2%", MemUsage: "25 MiB" };
            return { cancelled: true };
          }
          if (cmd === "model_request") {
            calls.push({ cmd, ...args });
            return args.messages.length
              ? { reply: "测试答复" }
              : { models: ["sample-chat"] };
          }
          if (cmd === "plugin:event|listen") return 1;
        },
      },
    });
  });
  await page.goto("/");
  await expect(page.locator(".pages")).toContainText("共 96 行");
});
test("旧库归入演示项目，项目切换与新增资源", async ({ page }) => {
  await expect(page.locator(".tree")).toContainText("示例订单库");
  await expect(
    page.getByLabel("当前项目").locator("option:checked"),
  ).toHaveText("演示项目");
  await page.getByTitle("新建项目", { exact: true }).click();
  await page.getByLabel("项目名称").fill("新的项目");
  await page.locator(".ant-modal .ant-btn-primary").click();
  await expect(page.locator(".ops-board:visible")).toContainText("新的项目");
  await expect(page.locator(".tree")).not.toContainText("示例订单库");
  await page
    .getByRole("navigation", { name: "主导航" })
    .getByRole("button", { name: "AI 中心", exact: true })
    .click();
  await page.getByRole("button", { name: "添加模型 API" }).click();
  await page.getByLabel("资源名称").fill("独立模型");
  await page.getByLabel("服务地址").fill("https://example.invalid/v1");
  await page.locator(".ant-modal .ant-btn-primary").click();
  await expect(page.locator(".chat-feed")).toContainText("独立模型");
  await page
    .locator(".space-rail")
    .getByRole("button", { name: "项目空间", exact: true })
    .click();
  await expect(page.getByLabel("当前项目")).toHaveValue("new");
  await page.getByLabel("当前项目").selectOption("project");
  await expect(page.locator(".tree")).not.toContainText("独立模型");
  await page.getByLabel("当前项目").selectOption("");
  await page
    .locator(".node-name")
    .filter({ hasText: "示例订单库" })
    .click({ button: "right" });
  await page.getByText("移至项目", { exact: true }).click();
  await page.locator(".ant-modal .ant-select").click();
  await page
    .locator(".ant-select-item-option")
    .filter({ hasText: "示例商城" })
    .click();
  await page.locator(".ant-modal .ant-btn-primary").click();
  await expect(page.locator(".op-row")).toHaveCount(3);
  await expect(page.locator(".ant-modal-wrap:visible")).toHaveCount(0);
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/ops-project.png",
  });
  await page.getByTitle("深色模式").click();
  await expect(page.locator(".ant-modal-wrap:visible")).toHaveCount(0);
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/ops-dark.png",
  });
});
test("资源会话保留、手动请求、Docker 取消、回到原查询", async ({ page }) => {
  await page.getByLabel("当前项目").selectOption("project");
  await page.locator(".resource-node").filter({ hasText: "应用主机" }).click();
  await page.getByText("连接 SSH", { exact: true }).click();
  await expect(page.locator(".status")).toContainText("SSH 会话 1");
  await page.locator(".resource-node").filter({ hasText: "本机引擎" }).click();
  await page.getByText("加载容器", { exact: true }).click();
  await expect(page.locator(".docker-list")).toContainText("example");
  await page.getByText("资源用量", { exact: true }).click();
  await expect(page.locator(".stat-strip")).toContainText("25 MiB");
  await page.getByText("最近 200 行日志", { exact: true }).click();
  await expect(page.locator(".container-detail pre")).toContainText("******");
  await expect(page.locator(".container-detail pre")).not.toContainText(
    "hidden",
  );
  await page.getByText("重启", { exact: true }).click();
  await expect(page.locator(".container-detail")).not.toContainText(
    "操作已执行",
  );
  await page
    .locator(".space-rail")
    .getByRole("button", { name: "AI 中心", exact: true })
    .click();
  await page.locator(".model-name").filter({ hasText: "模型服务" }).click();
  expect(
    await page.evaluate(() => (window as any).calls.map((c: any) => c.action)),
  ).toEqual(["list", "stats", "logs", "restart"]);
  await page.getByText("测试连接", { exact: true }).click();
  await expect(page.getByLabel("对话模型")).toHaveValue("sample-chat");
  await page.getByRole("textbox", { name: "对话内容" }).fill("你好");
  await page.getByText("发送", { exact: true }).click();
  await expect(page.locator(".chat-line.assistant")).toContainText("测试答复");
  expect(
    await page.evaluate(() => (window as any).calls.at(-1).messages),
  ).toEqual([{ role: "user", content: "你好" }]);
  await page.locator(".tabs .tab").filter({ hasText: "应用主机" }).click();
  await page.getByText("断开", { exact: true }).click();
  await expect(page.locator(".status")).toContainText("SSH 会话 0");
  await page.locator(".tabs .tab").filter({ hasText: "订单明细" }).click();
  await expect(page.locator(".pages")).toContainText("共 96 行");
  await expect(page.getByLabel("当前项目")).toHaveValue("");
});

test("项目和 AI 分区，保留搜索、项目、对话草稿与折叠状态", async ({ page }) => {
  const rail = page.getByRole("navigation", { name: "主导航" });
  const project = rail.getByRole("button", { name: "项目空间", exact: true });
  const ai = rail.getByRole("button", { name: "AI 中心", exact: true });
  await page.getByLabel("当前项目").selectOption("project");
  await expect(page.locator(".tree")).not.toContainText("模型服务");
  await expect(page.locator(".op-tiles button")).toHaveCount(3);
  await expect(page.locator(".top")).not.toContainText("数据传输");
  await page.getByLabel("当前项目").selectOption("");
  await page.getByLabel("搜索连接或对象").fill("订单");
  await ai.click();
  await expect(page.locator(".model-row")).toContainText("示例商城");
  await expect(page.locator(".model-row")).toContainText("测试环境");
  await expect(page.locator(".top")).not.toContainText("新建查询");
  await expect(page.getByTitle("新建查询 ⌘ T")).toBeHidden();
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/ai-center.png",
  });
  const search = page.getByLabel("搜索模型服务");
  await search.fill("missing");
  await expect(page.getByText("没有匹配的服务")).toBeVisible();
  await page.getByText("清除搜索").click();
  await page.locator(".model-name").click();
  await page.getByRole("textbox", { name: "对话内容" }).fill("草稿");
  await expect(page.locator(".status")).toContainText("示例商城");
  await project.click();
  await expect(page.getByLabel("当前项目")).toHaveValue("");
  await expect(page.getByLabel("搜索连接或对象")).toHaveValue("订单");
  await page.keyboard.press("Meta+b");
  await ai.click();
  await expect(page.locator(".sidebar")).toBeHidden();
  await page.getByRole("button", { name: "对话", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "对话内容" })).toHaveValue(
    "草稿",
  );
  await page.keyboard.press("Meta+b");
  await expect(page.locator(".chat-link")).toContainText("示例商城");
  await page
    .locator(".tabs .tab")
    .filter({ hasText: "模型服务" })
    .locator(".close")
    .click();
  await page.locator(".ant-modal .ant-btn-primary").click();
  await expect(page.locator(".model-center")).toBeVisible();
  await expect(ai).toHaveAttribute("aria-pressed", "true");
  expect(await page.evaluate(() => (window as any).calls)).toEqual([]);
});

test("最窄窗口拖动资源树按实际位移调整，收起后仍能切换工作区", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1000, height: 650 });
  const side = page.locator(".sidebar");
  const divider = (await page.locator(".divider.y").boundingBox())!;
  const width = (await side.boundingBox())!.width;
  await page.mouse.move(divider.x, divider.y + 10);
  await page.mouse.down();
  await page.mouse.move(divider.x + 24, divider.y + 10);
  await page.mouse.up();
  expect((await side.boundingBox())!.width).toBe(width + 24);
  await page.getByTitle("返回项目概览").click();
  await expect(page.locator(".space-home")).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await page.getByTitle("切换侧边栏 ⌘ B").click();
  await page
    .locator(".space-rail")
    .getByRole("button", { name: "AI 中心", exact: true })
    .click();
  await expect(page.locator(".model-name")).toBeVisible();
  await page.locator(".tab").filter({ hasText: "订单明细" }).click();
  await expect(page.locator(".pages")).toContainText("共 96 行");
  await expect(side).toBeHidden();
});

test("在 AI 中心跨项目查看和编辑服务，归属与对话各自保留", async ({ page }) => {
  const ai = page
    .locator(".space-rail")
    .getByRole("button", { name: "AI 中心", exact: true });
  await ai.click();
  await page.getByTitle("编辑模型服务").click();
  const modal = page.locator(".ant-modal");
  await expect(modal.locator(".ops-note").first()).toContainText("示例商城");
  await expect(page.getByLabel("服务地址")).toHaveValue(
    "http://localhost:11434",
  );
  await modal.locator(".ant-modal-close").click();
  await expect(modal).toBeHidden();
  await page.getByRole("button", { name: "添加模型 API" }).click();
  await expect(modal.locator(".ant-select").first()).toContainText("未分组");
  await page.getByLabel("资源名称").fill("通用助手");
  await page.getByLabel("服务地址").fill("https://example.invalid/v1");
  await page.getByLabel("默认模型").fill("example-chat");
  await modal.locator(".ant-btn-primary").click();
  await expect(page.locator(".chat-feed")).toContainText("通用助手");
  await page
    .getByRole("textbox", { name: "对话内容" })
    .fill("仅保留在通用助手中");
  await ai.click();
  const rows = page.locator(".model-row");
  await expect(rows).toHaveCount(2);
  await expect(rows.filter({ hasText: "通用助手" })).toContainText("未分组");
  await page.mouse.move(1, 1);
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/ai-services.png",
  });
  await page.getByLabel("搜索模型服务").fill("示例商城");
  await expect(rows).toHaveCount(1);
  await rows.getByText("对话", { exact: true }).click();
  await expect(page.getByRole("textbox", { name: "对话内容" })).toHaveValue("");
  await page.locator(".chat-link").filter({ hasText: "通用助手" }).click();
  await expect(page.getByRole("textbox", { name: "对话内容" })).toHaveValue(
    "仅保留在通用助手中",
  );
  await ai.click();
  await expect(page.getByLabel("搜索模型服务")).toHaveValue("示例商城");
  expect(await page.evaluate(() => (window as any).calls)).toEqual([]);
});

test("数据库按环境独立折叠，搜索、刷新与切换项目不破坏原状态", async ({
  page,
}) => {
  const tree = page.locator(".project-tree");
  const local = tree.getByRole("button", {
    name: "本地环境数据库",
    exact: true,
  });
  const dev = tree.getByRole("button", { name: "测试环境数据库", exact: true });
  const order = tree.getByTitle("预览 orders", { exact: true });
  await expect(local).toContainText("数据库1");
  await expect(dev).toContainText("数据库1");
  await expect(order).toBeVisible();
  await local.click();
  await expect(order).toBeHidden();
  await expect(dev).toHaveAttribute("aria-expanded", "true");
  await expect(tree.getByTitle("示例订单库", { exact: true })).toBeVisible();
  const search = page.getByLabel("搜索连接或对象");
  await search.fill("orders");
  await expect(order).toBeVisible();
  await expect(dev).toBeHidden();
  await local.click();
  await expect(order).toBeHidden();
  await search.fill("retail");
  await expect(order).toBeVisible();
  await search.clear();
  await expect(local).toHaveAttribute("aria-expanded", "false");
  await page.getByTitle("刷新项目资源").click();
  await expect(order).toBeHidden();
  await page.getByLabel("当前项目").selectOption("project");
  await expect(dev).toContainText("数据库0");
  await dev.click();
  await expect(tree.getByText("应用主机", { exact: true })).toBeVisible();
  await expect(tree.getByText("本机引擎", { exact: true })).toBeVisible();
  await page.getByLabel("当前项目").selectOption("");
  await expect(local).toHaveAttribute("aria-expanded", "false");
  await expect(dev).toHaveAttribute("aria-expanded", "true");
  await local.click();
  await page.locator(".tabs .tab").filter({ hasText: "订单明细" }).click();
  await page.mouse.move(1, 1);
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/project-database.png",
  });
  await page.getByTitle("深色模式").click();
  await page.screenshot({
    animations: "disabled",
    path: ".test-results/project-database-dark.png",
  });
  await page.getByTitle("本地环境新建连接").click();
  const dialog = page.locator(".ant-modal");
  await expect(dialog.locator(".fields .ant-select").first()).toContainText(
    "本地环境",
  );
  await dialog.getByText("PostgreSQL", { exact: true }).click();
  await expect(dialog.locator(".fields .ant-select").first()).toContainText(
    "本地环境",
  );
});

test("服务器和 Docker 分目录计数，搜索、右键及项目切换保留折叠状态", async ({
  page,
}) => {
  const project = page.getByLabel("当前项目");
  await project.selectOption("project");
  const tree = page.locator(".project-tree");
  const folder = (name: string) =>
    tree.getByRole("button", { name, exact: true });
  const hosts = folder("测试环境服务器");
  const docker = folder("本地环境Docker");
  const server = tree.locator(".resource-node").filter({ hasText: "应用主机" });
  const engine = tree.locator(".resource-node").filter({ hasText: "本机引擎" });
  await expect(hosts).toContainText("服务器1");
  await expect(folder("本地环境服务器")).toContainText("服务器0");
  await expect(docker).toContainText("Docker1");
  await expect(folder("测试环境Docker")).toContainText("Docker0");
  await expect(tree.locator(".env-group")).toHaveText([
    "本地环境1",
    "测试环境1",
  ]);
  await expect(tree).not.toContainText("模型服务");
  await tree.screenshot({
    path: ".test-results/resource-folders.png",
    animations: "disabled",
  });
  await server.click({ button: "right" });
  await expect(page.getByText("新建终端并连接", { exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await hosts.click();
  await expect(server).toBeHidden();
  await expect(engine).toBeVisible();
  await docker.click();
  await expect(engine).toBeHidden();
  const search = page.getByLabel("搜索连接或对象");
  await search.fill("服务器");
  await expect(server).toBeVisible();
  await expect(docker).toBeHidden();
  await search.fill("demo.invalid");
  await expect(server).toBeVisible();
  await search.fill("本机引擎");
  await expect(hosts).toBeHidden();
  await expect(engine).toBeVisible();
  await search.clear();
  await expect(hosts).toHaveAttribute("aria-expanded", "false");
  await project.selectOption("");
  await expect(hosts).toHaveAttribute("aria-expanded", "true");
  await expect(server).toBeHidden();
  await project.selectOption("project");
  await expect(hosts).toHaveAttribute("aria-expanded", "false");
  await expect(docker).toHaveAttribute("aria-expanded", "false");
  await hosts.click();
  await expect(server).toBeVisible();
  await expect(engine).toBeHidden();
});

test("目录加号直接打开对应资源表单，继承项目和环境", async ({ page }) => {
  const project = page.getByLabel("当前项目");
  const dialog = page.locator(".ant-modal:visible");
  for (const [id, name, env, kind] of [
    ["", "演示项目", "测试环境", "Docker"],
    ["project", "示例商城", "本地环境", "SSH 主机"],
    ["project", "示例商城", "本地环境", "Docker"],
  ]) {
    await project.selectOption(id);
    await page
      .locator(".tree")
      .getByTitle(env + "添加" + kind, { exact: true })
      .click();
    await expect(dialog.locator(".ant-modal-title")).toHaveText("添加" + kind);
    await expect(dialog.locator(".project-field .ant-select")).toContainText(
      name,
    );
    await expect(
      dialog
        .locator("label")
        .filter({ hasText: /^环境/ })
        .locator(".ant-select"),
    ).toContainText(env);
    await dialog.locator(".ant-modal-close").click();
    await expect(dialog).toHaveCount(0);
  }
  expect(await page.evaluate(() => (window as any).calls)).toEqual([]);
});

test("Docker 连接、重试、详情、日志和启停反馈只跟随对应请求", async ({
  page,
}) => {
  await page.getByLabel("当前项目").selectOption("project");
  await page.evaluate(() => {
    const w = window as any;
    const ipc = w.__TAURI_INTERNALS__,
      invoke = ipc.invoke;
    w.dockerCalls = [];
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async (v: string) => (w.copied = v) },
    });
    ipc.invoke = (cmd: string, args: any) => {
      if (cmd !== "docker_request") return invoke(cmd, args);
      w.dockerCalls.push(args.action);
      return new Promise((resolve, reject) => {
        w.answer = resolve;
        w.fail = reject;
      });
    };
  });
  const answer = (data: unknown) =>
    page.evaluate((value) => (window as any).answer(value), data);
  const fail = () => page.evaluate(() => (window as any).fail("引擎离线"));
  const api = {
    id: "a".repeat(64),
    compose: "store",
    name: "store-api",
    state: "running",
    image: "api:1.2",
    status: "Up 3 days",
  };
  const rows = {
    containers: [
      api,
      {
        ...api,
        id: "b".repeat(64),
        name: "store-worker",
        state: "exited",
        status: "Exited",
      },
      {
        ...api,
        id: "c".repeat(64),
        name: "cache",
        image: "redis:7",
        compose: "",
      },
    ],
  };
  const tab = page.locator(".op-session:visible");
  const btn = (name: string) => tab.getByRole("button", { name, exact: true });
  await page.locator(".resource-node").filter({ hasText: "本机引擎" }).click();
  await btn("加载容器").click();
  await expect(tab.locator(".docker-loading")).toContainText("正在连接");
  await expect(tab.locator(".op-skeleton").first()).toBeVisible();
  await tab.screenshot({ path: ".test-results/docker-loading.png" });
  await fail();
  await expect(tab.getByRole("alert")).toContainText("引擎离线");
  await btn("重试").click();
  await answer(rows);
  const list = tab.locator(".docker-list");
  const group = list.locator(".compose-toggle").first();
  await group.click();
  await expect(list.getByText("store-api")).toBeHidden();
  await tab.getByLabel("容器状态").selectOption("exited");
  await expect(list.getByText("store-worker")).toBeVisible();
  await expect(btn("重启")).toHaveCount(0);
  await expect(list.getByText("store-api")).toBeHidden();
  await tab.getByLabel("容器状态").selectOption("");
  await expect(group).toHaveAttribute("aria-expanded", "false");
  await group.click();
  await list.getByText("store-api").click();
  await btn("复制容器名").click();
  await expect
    .poll(() => page.evaluate(() => (window as any).copied))
    .toBe(api.name);
  await btn("复制完整容器 ID").click();
  await expect
    .poll(() => page.evaluate(() => (window as any).copied))
    .toBe(api.id);
  await btn("刷新").click();
  await expect(list.getByText("store-api")).toBeVisible();
  await expect(btn("刷新中")).toBeDisabled();
  await answer(rows);
  await btn("容器详情").click();
  await expect(btn("容器详情").locator(".op-loader")).toBeVisible();
  await answer({
    ports: [
      { host: "::", port: "8080", target: "80/tcp", mode: "published" },
      { target: "9090/tcp", mode: "exposed" },
    ],
    mounts: [
      {
        kind: "bind",
        source: "/srv/config",
        target: "/app/config",
        writable: false,
      },
    ],
    networks: [
      {
        name: "store_default",
        ipv4: "172.18.0.3",
        ipv6: "",
        gateway: "172.18.0.1",
      },
    ],
  });
  await expect(tab.getByRole("table", { name: "端口映射" })).toContainText(
    "[::]:8080",
  );
  await expect(tab.getByRole("table", { name: "挂载" })).toContainText("只读");
  await expect(tab.getByRole("table", { name: "网络" })).toContainText(
    "store_default",
  );
  await expect(page.locator(".ant-message-notice")).toHaveCount(0);
  await tab.screenshot({ path: ".test-results/docker-details.png" });
  await page.getByTitle("深色模式").click();
  await page.setViewportSize({ width: 1000, height: 650 });
  await tab.screenshot({ path: ".test-results/docker-compact.png" });
  expect(await tab.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(
    true,
  );
  await btn("资源用量").click();
  await expect(btn("资源用量").locator(".op-loader")).toBeVisible();
  await expect(btn("刷新").locator(".op-loader")).toHaveCount(0);
  await answer({
    CPUPerc: "2%",
    MemUsage: "10 MiB",
    NetIO: "10 MB",
    BlockIO: "0 B",
  });
  await btn("最近 200 行日志").click();
  await expect(tab.getByRole("status")).toContainText("正在读取最近");
  await answer({ logs: "line\n".repeat(170) + "token=hidden\nReady" });
  const log = tab.locator("pre");
  await expect(log).not.toContainText("hidden");
  await expect
    .poll(() => log.evaluate((el) => el.scrollTop))
    .toBeGreaterThan(0);
  await tab.getByLabel("搜索日志").fill("ready");
  await expect(log).toHaveText("Ready");
  await tab.getByLabel("自动滚动").click();
  await tab.getByLabel("搜索日志").clear();
  await btn("重启").click();
  await expect(btn("重启").locator(".op-loader")).toBeVisible();
  await answer({ ok: true });
  await expect(btn("刷新中")).toBeVisible();
  await fail();
  await btn("重新加载").click();
  await answer(rows);
  expect(await page.evaluate(() => (window as any).dockerCalls)).toEqual([
    "list",
    "list",
    "list",
    "details",
    "stats",
    "logs",
    "restart",
    "list",
    "list",
  ]);
});
