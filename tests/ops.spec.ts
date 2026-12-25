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
  await page.getByLabel("项目密码", { exact: true }).fill("fixture-project");
  await page.getByLabel("确认项目密码").fill("fixture-project");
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
  await expect(page.locator(".meters")).toContainText("25 MiB");
  await page.getByText("最近 200 行日志", { exact: true }).click();
  await expect(page.locator(".container-detail pre")).toContainText("******");
  await expect(page.locator(".container-detail pre")).not.toContainText(
    "hidden",
  );
  await page.getByText("重启", { exact: true }).click();
  await page.getByRole("button", { name: "继续确认" }).click();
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
  await page.getByRole("button", { name: "继续确认" }).click();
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

test("Docker 资源、暂停日志、二次确认与批量部分失败", async ({ page }) => {
  await page.getByLabel("当前项目").selectOption("project");
  await page.evaluate(() => {
    const w = window as any,
      ipc = w.__TAURI_INTERNALS__,
      invoke = ipc.invoke;
    w.requests = [];
    const rows = ["worker", "cache"].map((name, i) => ({
      id: String(i + 1).repeat(64),
      compose: i ? "" : "demo",
      name,
      state: "running",
      image: "demo:latest",
      status: "Up",
    }));
    ipc.invoke = async (cmd: string, args: any) => {
      if (cmd !== "docker_request") return invoke(cmd, args);
      w.requests.push(args.action);
      switch (args.action) {
        case "list":
          return { containers: rows };
        case "logs":
          return {
            logs:
              "2026-01-01T00:00:00.000000001Z INFO running" +
              (args.options.since
                ? "\n2026-01-01T00:00:01.000000001Z ERROR token=hidden"
                : ""),
          };
        case "images":
          return {
            rows: [["demo", "latest", "1 MB", "today", "sha256:sample"]],
          };
        case "projects":
          return { rows: [["demo", "running", "/demo/compose.yaml"]] };
        case "projectRead":
          return { text: "services: {}", revision: "x" };
        case "networks":
          return { rows: [["fixture-net", "bridge", "local", "test"]] };
        case "network":
          return { rows: [["worker", "192.0.2.2", ""]] };
        case "volumes":
          return { rows: [["fixture-volume", "local", "2 MB", "1"]] };
        case "volume":
          return { rows: [["worker", "/data", "true"]] };
        case "files":
          return { rows: [["file", "example.cfg"]] };
        case "read":
          return { text: "MODE=demo", revision: "sample" };
        case "batchRestart":
          return {
            failed: true,
            results: [
              { id: rows[0].id, ok: true },
              { id: rows[1].id, ok: false, error: "已断开" },
            ],
          };
        default:
          return { cancelled: true };
      }
    };
  });
  const tab = page.locator(".op-session:visible");
  const click = (name: string) =>
    tab.getByRole("button", { name, exact: true }).click();
  const calls = () => page.evaluate(() => (window as any).requests as string[]);
  await page.locator(".resource-node").filter({ hasText: "本机引擎" }).click();
  await click("加载容器");
  await click("最近 200 行日志");
  await expect(tab.locator("pre")).toContainText("ERROR");
  await expect(tab.locator("pre")).not.toContainText("hidden");
  await expect(tab.locator("pre")).toHaveText(/running\s+2026/);
  await click("暂停追踪");
  const before = await calls();
  await page.waitForTimeout(1700);
  expect(await calls()).toEqual(before);
  await click("文件");
  await click("example.cfg");
  await expect(tab.locator("textarea")).toHaveValue("MODE=demo");
  await click("备份并保存");
  await page.locator(".ant-modal-confirm .ant-btn-default").click();
  expect(await calls()).not.toContain("write");
  await click("镜像");
  await click("删除");
  await page.getByRole("button", { name: "继续确认" }).click();
  await expect.poll(calls).toContain("removeImage");
  await click("网络");
  await click("关联容器");
  await expect(tab).toContainText("192.0.2.2");
  await click("存储卷");
  await click("关联容器");
  await expect(tab).toContainText("/data");
  await click("Compose");
  await click("打开配置");
  await page.getByRole("button", { name: "继续确认" }).click();
  await expect(tab.locator("textarea")).toHaveValue("services: {}");
  await click("新建容器");
  await expect(tab.getByPlaceholder("web")).toBeVisible();
  await click("容器");
  await tab.getByText("多选", { exact: true }).click();
  await tab.getByLabel("选择 worker").check();
  await tab.getByLabel("选择 cache").check();
  await click("批量重启");
  await expect(page.locator(".ant-modal-confirm")).toContainText("worker");
  await page.getByRole("button", { name: "继续确认" }).click();
  await expect(tab).toContainText("完成");
  await expect(tab).toContainText("已断开");
  expect((await calls()).filter((x) => x === "batchRestart")).toHaveLength(1);
});

test("Docker 编辑器按原文读写配置，确认框不带文件内容或环境变量值", async ({
  page,
}) => {
  await page.getByLabel("当前项目").selectOption("project");
  const raw = [
    "# password: example",
    "services:",
    "  web:",
    "    image: example",
    "    environment:",
    "      API_TOKEN: fixture-only",
    "      DSN: scheme://example:fixture-only@host.invalid",
    "      ID: '13800000000'",
    "",
  ].join("\n");
  await page.evaluate((text) => {
    const w = window as any,
      ipc = w.__TAURI_INTERNALS__,
      invoke = ipc.invoke;
    w.submissions = {};
    ipc.invoke = async (cmd: string, args: any) => {
      if (cmd !== "docker_request") return invoke(cmd, args);
      switch (args.action) {
        case "list":
          return {
            containers: [
              {
                id: "b".repeat(64),
                name: "demo",
                state: "running",
                compose: "",
                image: "example",
                status: "Up",
              },
            ],
          };
        case "files":
          return { rows: [["file", "config.yaml"]] };
        case "projects":
          return { rows: [["demo", "running", "/demo/compose.yaml"]] };
        case "read":
        case "composeOpen":
        case "projectRead":
          return {
            text,
            revision: args.action,
            file: args.action === "composeOpen" ? "local.yaml" : undefined,
          };
        default:
          w.submissions[args.action] = args.options;
          return { cancelled: true };
      }
    };
  }, raw);
  const tab = page.locator(".op-session:visible");
  const click = (name: string) =>
    tab.getByRole("button", { name, exact: true }).click();
  const proceed = async () => {
    const confirm = page.locator(".ant-modal-confirm");
    await expect(confirm).toBeVisible();
    await expect(confirm).not.toContainText("fixture-only");
    await confirm.getByRole("button", { name: "继续确认" }).click();
    await expect(confirm).toHaveCount(0);
  };
  const submission = (action: string) =>
    page.evaluate((k) => (window as any).submissions[k], action);
  await page.locator(".resource-node").filter({ hasText: "本机引擎" }).click();
  await click("加载容器");
  await click("文件");
  await click("config.yaml");
  const editor = tab.locator("textarea");
  await expect(editor).toHaveValue(raw);
  const changed = raw.replace("image: example", "image: example:2");
  await editor.fill(changed);
  await click("备份并保存");
  await proceed();
  expect(await submission("write")).toEqual({
    path: "/config.yaml",
    revision: "read",
    text: changed,
  });
  await click("Compose");
  await click("打开本机配置");
  await expect(editor).toHaveValue(raw);
  await click("保存配置");
  await proceed();
  expect(await submission("composeSave")).toMatchObject({
    text: raw,
    revision: "composeOpen",
  });
  await click("打开配置");
  await proceed();
  await expect(editor).toHaveValue(raw);
  await editor.fill(changed);
  await click("写回项目");
  await proceed();
  expect(await submission("projectWrite")).toMatchObject({
    name: "demo",
    text: changed,
    path: "/demo/compose.yaml",
    revision: "projectRead",
  });
  await click("预览部署");
  await proceed();
  expect(await submission("deploy")).toMatchObject({
    name: "demo",
    text: changed,
  });
  await click("新建容器");
  await tab.getByPlaceholder("web", { exact: true }).fill("example");
  await tab.getByPlaceholder("nginx:alpine").fill("example");
  const env = "TOKEN=fixture-only";
  await tab.getByPlaceholder("MODE=demo").fill(env);
  await click("预览并创建");
  await proceed();
  expect(await submission("create")).toMatchObject({ env });
});

test("独立容器的更新预览、取消及手动回滚绑定镜像与容器 ID", async ({
  page,
}) => {
  await page.getByLabel("当前项目").selectOption("project");
  await page.evaluate(() => {
    const w = window as any,
      ipc = w.__TAURI_INTERNALS__,
      invoke = ipc.invoke;
    w.changes = [];
    const versions = ["shop:1", "shop:2"].map((image, i) => ({
      id: String(i + 1).repeat(64),
      name: "shop",
      image,
      digest: "sha256:" + (i ? "b" : "a").repeat(64),
      network: "bridge",
      ports: ["127.0.0.1:8000 → 80/tcp"],
      mounts: 1,
      variables: i + 3,
      restart: "always",
      health: true,
    }));
    let index = 0;
    ipc.invoke = async (cmd: string, args: any) => {
      if (cmd !== "docker_request") return invoke(cmd, args);
      const current = versions[index],
        next = versions[1 - index];
      switch (args.action) {
        case "list":
          return {
            containers: [
              { ...current, state: "running", status: "Up", compose: "" },
            ],
          };
        case "updatePreview":
        case "rollbackPreview":
          return {
            current,
            next: index
              ? { ...next, name: "shop-old-12345678" }
              : { ...next, id: null },
            rollback: !!index,
            revision: "rev" + index,
          };
        case "updateImage":
        case "rollback":
          w.changes.push([args.action, args.container, args.options]);
          if (w.changes.length === 1) return { cancelled: true };
          index = 1 - index;
          return { created: next.id, backup: "shop-old-12345678" };
        default:
          throw Error(args.action);
      }
    };
  });
  const tab = page.locator(".op-session:visible");
  const click = (name: string) =>
    tab.getByRole("button", { name, exact: true }).click();
  await page.locator(".resource-node").filter({ hasText: "本机引擎" }).click();
  await click("加载容器");
  await tab.getByPlaceholder("筛选 Compose、容器或镜像").fill("shop:1");
  await click("更新与回滚");
  const dialog = page.getByRole("dialog");
  const submit = dialog.getByRole("button", { name: "确认更新" });
  await expect(submit).toBeDisabled();
  await dialog.getByText("预览本地镜像").click();
  await expect(submit).toBeEnabled();
  await dialog.getByLabel("目标镜像").fill("shop:2");
  await expect(submit).toBeDisabled();
  await dialog.getByText("预览本地镜像").click();
  await expect(dialog.getByText("4 项")).toBeVisible();
  await submit.click();
  await expect(dialog).toBeVisible();
  await submit.click();
  await expect(tab.getByText(/更新完成/)).toBeVisible();
  await click("更新与回滚");
  await dialog.getByText("回滚版本").click();
  await dialog.getByText("检查旧版本").click();
  await expect(dialog.getByText(/旧容器 shop-old/)).toBeVisible();
  await dialog.getByRole("button", { name: "确认回滚" }).click();
  await expect(tab.getByText(/回滚完成/)).toBeVisible();
  const actions = await page.evaluate(() => (window as any).changes);
  expect(actions).toHaveLength(3);
  expect(actions[1]).toEqual([
    "updateImage",
    "1".repeat(64),
    { name: "shop", image: "shop:2", revision: "rev0", ids: ["b".repeat(64)] },
  ]);
  expect(actions[2]).toEqual([
    "rollback",
    "2".repeat(64),
    {
      name: "shop",
      image: "",
      revision: "rev1",
      ids: ["a".repeat(64), "1".repeat(64)],
    },
  ]);
});

for (const multi of [false, true]) {
  const paths = multi
    ? [
        "/opt/store/z-base.yaml",
        "/opt/store/环境/dev override.yml",
        "/opt/store/a-region.yml",
      ]
    : ["/opt/store/compose.yaml"];
  const envPaths = multi
    ? ["/opt/store/z-base.env", "/opt/store/环境/a dev.env"]
    : [];
  test(
    multi
      ? "Compose 多文件合并顺序、只读路径及回滚"
      : "Compose 服务双确认、配置变化、自动恢复和手动回滚",
    async ({ page }) => {
      await page.getByLabel("当前项目").selectOption("project");
      await page.evaluate(
        ({ paths, envPaths }) => {
          const w = window as any,
            ipc = w.__TAURI_INTERNALS__,
            invoke = ipc.invoke;
          w.switches = [];
          const name = "store-web-1",
            project = "store";
          let id = "1".repeat(64);
          ipc.invoke = async (cmd: string, args: any) => {
            if (cmd !== "docker_request") return invoke(cmd, args);
            const current = {
              id,
              name,
              compose: project,
              state: "running",
              status: "Up",
              image: "web:2",
              digest: "sha256:" + "b".repeat(64),
              network: "store_default",
              mounts: 1,
              ports: ["127.0.0.1:8080 → 80/tcp"],
              variables: 3,
              restart: "always",
              health: true,
            };
            switch (args.action) {
              case "list":
                return { containers: [current] };
              case "projects":
                return { rows: [[project, "running", paths.join(",")]] };
              case "composeTarget":
                return {
                  project,
                  service: "web",
                  directory: "/opt/store",
                  envFiles: envPaths.join(","),
                  path:
                    paths.length === 1 && w.switches.length === 2
                      ? "-"
                      : paths.join(","),
                  reference: current.image,
                };
              case "composeUpdatePreview":
              case "composeRollbackPreview": {
                if (args.options.envFiles !== envPaths.join(","))
                  throw Error("环境文件顺序不符");
                const rollback = args.action === "composeRollbackPreview";
                return {
                  current,
                  changes: ["默认环境变量"],
                  next: {
                    ...current,
                    id: null,
                    image: rollback ? "web:1" : args.options.image,
                    digest: "sha256:" + (rollback ? "a" : "c").repeat(64),
                    variables: 4,
                  },
                  revision: "revision",
                  rollback,
                };
              }
              case "composeUpdate":
              case "composeRollback":
                w.switches.push(args);
                if (w.switches.length === 1) return { cancelled: true };
                id = String(w.switches.length).repeat(64);
                return w.switches.length === 2
                  ? {
                      failed: true,
                      error: "验证失败，已恢复原服务",
                      created: id,
                    }
                  : { created: id };
              default:
                throw Error(args.action);
            }
          };
        },
        { paths, envPaths },
      );
      const tab = page.locator(".op-session:visible");
      const click = (name: string) =>
        tab.getByRole("button", { name, exact: true }).click();
      await page
        .locator(".resource-node")
        .filter({ hasText: "本机引擎" })
        .click();
      await click("加载容器");
      if (multi) {
        await click("Compose");
        await expect(
          tab.getByRole("list", { name: "配置合并顺序" }).locator("code"),
        ).toHaveText(paths);
        await expect(tab.getByText("多文件只读")).toBeVisible();
        await expect(tab.getByRole("button", { name: "打开配置" })).toHaveCount(
          0,
        );
        await click("容器");
      }
      await click("更新与回滚");
      const dialog = page.getByRole("dialog");
      await expect(dialog.getByText("store / web")).toBeVisible();
      const files = dialog
        .getByRole("list", { name: "配置合并顺序" })
        .locator("code");
      const envFiles = dialog
        .getByRole("list", { name: "环境文件加载顺序" })
        .locator("code");
      if (multi) await expect(files).toHaveText(paths);
      await expect(envFiles).toHaveText(envPaths);
      await dialog.getByLabel("目标镜像").fill("web:3");
      await dialog.getByText("预览本地镜像").click();
      await expect(dialog.getByText("4 项")).toBeVisible();
      await expect(dialog.getByText(/可写层会丢失/)).toBeVisible();
      await expect(dialog.getByText(/默认环境变量/)).toBeVisible();
      await page.screenshot({
        path: test
          .info()
          .outputPath(multi ? "compose-multi.png" : "compose-update.png"),
        animations: "disabled",
      });
      const submit = dialog.getByRole("button", { name: "确认更新" });
      await submit.click();
      await expect(dialog).toBeVisible();
      await submit.click();
      await expect(tab.getByRole("alert")).toContainText("已恢复原服务");
      await click("更新与回滚");
      await dialog.getByText("回滚版本").click();
      const check = dialog.getByText("检查旧版本");
      const rollback = dialog.getByRole("button", { name: "确认回滚" });
      if (multi) {
        await page.setViewportSize({ width: 1000, height: 660 });
        await expect(files).toHaveText(paths);
        await expect(envFiles).toHaveText(envPaths);
        await expect(dialog.getByLabel("原 Compose 配置")).toHaveCount(0);
        await expect(rollback).toBeDisabled();
        await check.click();
        await expect(rollback).toBeEnabled();
        expect(
          await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth),
        ).toBeTruthy();
      } else {
        await expect(check).toBeDisabled();
        const input = dialog.getByLabel("原 Compose 配置");
        await input.fill("services: {}");
        await check.click();
        await expect(rollback).toBeEnabled();
        await input.fill("services: {web: {image: 'web:1'}}");
        await expect(rollback).toBeDisabled();
        await check.click();
      }
      await rollback.click();
      await expect(tab.getByText(/回滚完成/)).toBeVisible();
      const changes = await page.evaluate(() => (window as any).switches);
      expect(changes).toHaveLength(3);
      expect(changes[1]).toMatchObject({
        action: "composeUpdate",
        container: "1".repeat(64),
        options: {
          project: "store",
          service: "web",
          image: "web:3",
          name: "store-web-1",
          path: paths.join(","),
          envFiles: envPaths.join(","),
          directory: "/opt/store",
          revision: "revision",
          ids: ["b".repeat(64), "c".repeat(64)],
        },
      });
      expect(changes[2]).toMatchObject({
        action: "composeRollback",
        container: "2".repeat(64),
        options: {
          path: multi ? paths.join(",") : "-",
          envFiles: envPaths.join(","),
          image: "",
          ids: ["b".repeat(64), "a".repeat(64)],
        },
      });
    },
  );
}

test("Docker 项目拓扑、只读差异、诊断、历史采样、日志中心和发布记录", async ({
  page,
}) => {
  await page.getByLabel("当前项目").selectOption("project");
  await page.evaluate(() => {
    const w = window as any,
      ipc = w.__TAURI_INTERNALS__,
      invoke = ipc.invoke;
    const rows = ["web", "db", "worker", "web"].map((service, i) => ({
      id: String(i + 1).repeat(64),
      service,
      name: "store-" + service + "-" + (i === 3 ? 2 : 1),
      image: service + ":2",
      compose: "store",
      state: i === 2 ? "exited" : "running",
      status: "Up",
      health: i === 0 ? "unhealthy" : i === 1 ? "healthy" : null,
      streak: i === 0 ? 3 : 0,
      restarts: i === 0 ? 4 : 0,
      exit: i === 2 ? 137 : 0,
      oom: i === 2,
      started: "2026-01-02T00:00:00Z",
      finished: "",
      policy: "always",
      depends:
        i === 1 ? [] : [{ name: i === 2 ? "web" : "db", condition: "健康" }],
      ports:
        i === 0
          ? [
              {
                host: "127.0.0.1",
                port: "9080",
                target: "80/tcp",
                mode: "published",
              },
            ]
          : [],
    }));
    let samples = 0;
    w.calls = [];
    ipc.invoke = async (cmd: string, a: any) => {
      if (cmd !== "docker_request") return invoke(cmd, a);
      w.calls.push(a.action);
      switch (a.action) {
        case "list":
          return { containers: rows };
        case "projects":
          return { rows: [["store", "running", "/demo/store.yaml"]] };
        case "composeOverview":
          return { rows };
        case "diagnose":
          return rows.find((x) => x.id === a.container);
        case "composeTarget":
          return {
            project: "store",
            service: "web",
            directory: "/demo",
            path: "/demo/store.yaml",
            envFiles: "/demo/base.env,/demo/dev.env",
            reference: "web:2",
          };
        case "composeCompare":
          return {
            matches: false,
            rows: [
              {
                label: "镜像引用",
                actual: "web:2",
                desired: "web:1",
                changed: true,
              },
              {
                label: "端口映射",
                actual: "*:9080 → 80/tcp",
                desired: "*:8080 → 80/tcp",
                changed: true,
              },
              {
                label: "环境变量（显式声明）",
                actual: "2 项一致",
                desired: "3 项声明，1 项不同",
                changed: true,
              },
            ],
          };
        case "logs":
          return {
            logs:
              a.container === rows[0].id
                ? "2026-01-02T00:00:02.000000000Z ERROR token=hidden"
                : "2026-01-02T00:00:01.000000000Z INFO database ready",
          };
        case "stats":
          return {
            CPUPerc:
              [19, 37, 24, 62, 47, 26, 31, 51, 32, 18][samples++ % 10] + "%",
            MemUsage: 120 + samples * 4 + " MiB / 1 GiB",
            NetIO: samples * samples + " kB / " + samples * 4 + " kB",
            BlockIO:
              samples * 4 + " kB / " + Math.floor(samples / 2) * 3 + " kB",
          };
        case "releaseHistory":
          return {
            rows: [
              {
                name: rows[0].name,
                id: "a",
                created: rows[0].id,
                container: "4".repeat(64),
                time: "2026-01-02T09:00:00Z",
                before: "web:1",
                after: "web:2",
                beforeId: "sha256:" + "a".repeat(64),
                afterId: "sha256:" + "b".repeat(64),
                status: 1,
                rollback: false,
              },
            ],
            more: false,
          };
        case "composeRollbackPreview":
          return {
            rollback: true,
            current: { digest: "sha256:" + "b".repeat(64) },
            next: { digest: "sha256:" + "c".repeat(64) },
          };
        default:
          throw Error(a.action);
      }
    };
  });
  const tab = page.locator(".op-session:visible"),
    btn = (name: string) => tab.getByRole("button", { name, exact: true }),
    click = (name: string) => btn(name).click(),
    dialog = page.getByRole("dialog");
  await page.locator(".resource-node").filter({ hasText: "本机引擎" }).click();
  await click("加载容器");
  await click("Compose");
  await click("项目详情");
  await expect(dialog).toContainText("3 个服务");
  await expect(dialog).toContainText("127.0.0.1:9080");
  const graph = dialog.getByLabel("服务依赖拓扑");
  await dialog
    .locator("tbody button")
    .filter({ hasText: /^web$/ })
    .first()
    .click();
  await expect(graph).toContainText("worker");
  await expect(graph).toContainText("db");
  await page.screenshot({
    path: test.info().outputPath("topology.png"),
    animations: "disabled",
  });
  await graph.getByRole("button", { name: /db/ }).click();
  await expect(graph.locator("strong")).toHaveText("db");
  await dialog.getByRole("button", { name: "打开容器 store-web-1" }).click();
  await click("更新与回滚");
  await dialog.getByText("配置差异", { exact: true }).click();
  await dialog.getByText("核对配置", { exact: true }).click();
  await expect(dialog).toContainText("1 项不同");
  await expect(dialog.getByText("确认更新")).toHaveCount(0);
  await page.screenshot({
    path: test.info().outputPath("compare.png"),
    animations: "disabled",
  });
  await dialog.locator(".ant-modal-close").click();
  await click("异常诊断");
  await expect(tab).toContainText("连续失败 3 次");
  await page.screenshot({
    path: test.info().outputPath("diagnosis.png"),
    animations: "disabled",
  });
  await click("查看监控");
  await expect(tab).toContainText("1 次采样");
  await click("资源用量");
  await expect(tab).toContainText("2 次采样");
  await click("暂停采样");
  await expect(tab.locator(".meters")).toContainText("128 MiB");
  for (let count = 3; count <= 10; count++) {
    await click("资源用量");
    await expect(tab).toContainText(count + " 次采样");
  }
  await tab.getByText("15 分钟", { exact: true }).click();
  await expect(tab.locator(".meters")).toContainText("窗口峰值 62.0%");
  await page.screenshot({
    path: test.info().outputPath("metrics.png"),
    animations: "disabled",
  });
  await click("日志中心");
  await tab.getByText("store-db-1", { exact: true }).click();
  const pre = tab.locator("pre");
  await expect(pre).toContainText("database ready");
  await expect(pre).toContainText("******");
  await expect(pre).not.toContainText("hidden");
  await click("暂停追踪");
  expect((await pre.innerText()).indexOf("database ready")).toBeLessThan(
    (await pre.innerText()).indexOf("ERROR"),
  );
  await tab.getByLabel("搜索日志").fill("error");
  await expect(pre.locator("mark")).toHaveText("ERROR");
  await expect(pre).not.toContainText("database ready");
  await tab.getByLabel("搜索日志").fill("");
  await expect(pre).toContainText("database ready");
  await page.screenshot({
    path: test.info().outputPath("logs.png"),
    animations: "disabled",
  });
  await click("发布记录");
  await expect(tab).toContainText("web:1");
  await page.screenshot({
    path: test.info().outputPath("history.png"),
    animations: "disabled",
  });
  await click("检查回滚");
  await dialog.getByText("检查旧版本").click();
  await expect(dialog).toContainText("与发布记录不符");
  await expect(dialog.getByRole("button", { name: "确认回滚" })).toBeDisabled();
  expect(await page.evaluate(() => (window as any).calls)).not.toContain(
    "composeRollback",
  );
});
