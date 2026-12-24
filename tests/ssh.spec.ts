import { test, expect, type Page } from "@playwright/test";
test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const hosts = ["应用节点", "日志节点", "另一环境"].map((name, i) => ({
      name,
      id: "ssh-" + i,
      kind: "ssh",
      env: i === 2 ? "prod" : "dev",
      project: "app",
      host: "server" + i + ".invalid",
      user: "tester",
      port: 22,
      ssh: { mode: "password", keyPath: "", reconnect: true, remember: true },
      hasKey: true,
    }));
    const actions: string[] = [];
    const live: any = {};
    const sessions: { id: string; session: string; size: number[] }[] = [];
    const metrics: string[] = [];
    let sample = 0,
      idle = 0,
      rx = 0,
      tx = 0;
    const closed: string[] = [];
    Object.assign(window, {
      isTauri: true,
      actions,
      hosts,
      live,
      sessions,
      metrics,
      closedSessions: closed,
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      __TAURI_INTERNALS__: {
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd: string, a: any) => {
          if (cmd === "inventory")
            return {
              profiles: [],
              drivers: [],
              ops: {
                projects: [{ id: "app", name: "商城项目" }],
                links: [],
                assets: hosts,
              },
            };
          if (cmd === "ssh_test") return "SHA256:example";
          if (cmd === "ssh_key_file") return "/demo/test-key";
          if (cmd === "ssh_connect") {
            actions.push(cmd);
            sessions.push({ id: a.id, session: a.session, size: a.size });
            live[a.id] = a.output;
            a.output.onmessage({
              data: Array.from(
                new TextEncoder().encode(
                  "Welcome to Linux\r\ntester@server:~$ ",
                ),
              ),
            });
            return;
          }
          if (cmd === "ssh_interact") {
            if (a.close) {
              actions.push("close");
              closed.push(a.session);
            }
            if (a.size)
              sessions.find((x) => x.session === a.session)!.size = a.size;
            return;
          }
          if (cmd === "ssh_monitor") {
            actions.push(cmd);
            metrics.push(a.session);
            sample++;
            idle +=
              sample <= 2
                ? 70
                : [66, 75, 85, 56, 35, 41, 52, 61, 79, 63][sample % 10];
            rx += [9600, 3500, 4300, 5600, 2800, 6300, 7200, 4800][sample % 8];
            tx += [2500, 640, 2200, 600, 850, 1000, 1300][sample % 7];
            return [
              "cpu " + sample * 100 + " " + idle,
              "mem 8388608 6291456",
              "disk 104857600 62914560",
              "net " + rx + " " + tx,
              "24 3.1 1.2 worker",
              ...Array.from(
                { length: 20 },
                (_, i) => 50 + i + " 1.4 0.6 service-" + i,
              ),
            ].join("\n");
          }
          if (cmd === "ssh_batch") {
            actions.push(cmd + ":" + a.targets.length + ":" + a.command);
            return [{ id: "ssh-0", result: { code: 0, output: "执行成功" } }];
          }
          if (cmd === "ssh_book") return [1, 2, 3];
          if (cmd === "ssh_files") {
            const r = a.request;
            actions.push(r.action);
            if (r.action === "choose")
              return {
                path: "",
                root: "工作目录",
                rows: [{ name: "note.txt", dir: false, size: 64 }],
              };
            if (r.action === "list")
              return {
                path: "/srv",
                rows: [
                  { name: "app.txt", dir: false, size: 600, mode: "644" },
                  { name: "logs", dir: true, mode: "755" },
                ],
              };
            if (r.action === "read") return { text: "示例文本", version: "v1" };
            if (r.action === "save") return { backup: "app.txt.bak" };
            return { bytes: 64 };
          }
          return 1;
        },
      },
    });
  });
  await page.goto("/");
  await page.getByLabel("当前项目").selectOption("app");
});
async function open(page: Page, name = "应用节点") {
  await page.locator(".resource-node").filter({ hasText: name }).click();
  await page.locator(".ssh-pane:visible").getByText("连接 SSH").click();
  await expect(page.locator(".ssh-pane:visible")).toContainText("已连接");
}
const calls = (page: Page) =>
  page.evaluate(() => (window as any).actions as string[]);
test("SSH 表单可测试密码、选择私钥，改目标后清空密码", async ({ page }) => {
  await page.getByRole("button", { name: "添加SSH 主机" }).first().click();
  await page.getByLabel("资源名称").fill("演示主机");
  await page.getByLabel("SSH 主机地址").fill("example.invalid");
  await page.getByLabel("SSH 用户名").fill("demo");
  const pass = page.locator(".ant-modal input[type=password]");
  await pass.fill("temporary");
  await page.locator(".ant-modal").getByText("测试连接").click();
  await expect(page.locator(".ssh-result")).toContainText("认证成功");
  await page.getByLabel("SSH 用户名").fill("other");
  await expect(pass).toHaveValue("");
  await page
    .locator(".ant-select-selection-item")
    .filter({ hasText: "密码" })
    .click();
  await page
    .locator(".ant-select-item-option:visible")
    .filter({ hasText: "指定私钥" })
    .click();
  await page.getByText("选择私钥", { exact: true }).click();
  await expect(
    page.locator(".ant-modal input[readonly]:not([type=search])"),
  ).toHaveValue("test-key");
  await page.screenshot({
    path: ".test-results/ssh-form.png",
    animations: "disabled",
  });
});
test("分屏独立连接和断开，搜索、字号、故障重连、正常退出", async ({ page }) => {
  await open(page);
  await page.getByTitle("左右分屏").click();
  await page.getByText("连接 SSH").click();
  await expect(page.locator(".status")).toContainText("SSH 会话 2");
  await page.getByTitle("增大字体").click();
  await expect(page.locator(".ssh-head")).toContainText("15");
  await page.getByTitle("搜索终端").click();
  await page.getByPlaceholder("搜索终端输出").fill("Linux");
  await page.getByPlaceholder("搜索终端输出").press("Enter");
  await page.getByTitle("关闭搜索").click();
  await page.locator(".ssh-pane").first().getByText("断开").click();
  await expect(page.locator(".status")).toContainText("SSH 会话 1");
  await page.evaluate(() =>
    (window as any).live["ssh-0"].onmessage({ end: true }),
  );
  await expect(page.getByText("取消重连")).toBeVisible();
  await expect
    .poll(
      async () => (await calls(page)).filter((x) => x === "ssh_connect").length,
    )
    .toBe(3);
  await page.evaluate(() =>
    (window as any).live["ssh-0"].onmessage({ end: false }),
  );
  await expect(page.locator(".status")).toContainText("SSH 会话 0");
  await expect(page.getByText("取消重连")).toHaveCount(0);
});
test("文件双栏拖入后先确认、编辑备份、权限和主机监控", async ({ page }) => {
  await open(page);
  await page.getByText("文件管理", { exact: true }).click();
  await page.getByText("选择文件夹").click();
  const file = page.getByText("note.txt", { exact: true });
  await expect(file).toBeVisible();
  await page.screenshot({
    path: ".test-results/ssh-files.png",
    animations: "disabled",
  });
  await file.dragTo(page.locator(".file-pane").last());
  await expect(page.getByText("上传文件", { exact: true })).toBeVisible();
  expect(await calls(page)).not.toContain("upload");
  await page.locator(".ant-modal-confirm .ant-btn-primary").click();
  await expect.poll(() => calls(page)).toContain("upload");
  await page.getByTitle("在线编辑").click();
  await page.getByLabel("远端文件内容").fill("修改后");
  await page.locator(".ant-modal-footer:visible .ant-btn-primary").click();
  await page.getByText("备份并保存").click();
  await expect.poll(() => calls(page)).toContain("save");
  await page.getByTitle("修改权限").last().click();
  await page.getByLabel("八进制权限").fill("640");
  await page.getByText("确认修改").click();
  await expect.poll(() => calls(page)).toContain("chmod");
  await page.getByText("主机监控", { exact: true }).click();
  await expect(page.locator(".metrics")).toContainText("25%");
  await expect(page.locator(".monitor")).toContainText("worker");
});
test("命令收藏密文、参数替换、同环境多主机确认后才执行", async ({ page }) => {
  await open(page, "另一环境");
  await open(page, "日志节点");
  await open(page);
  await page.getByRole("button", { name: "快捷命令", exact: true }).click();
  const panel = page.locator(".commands");
  await expect(panel).not.toContainText("另一环境");
  await expect(page.getByLabel("命令名称")).toHaveCount(0);
  await panel.getByLabel("命令模板").fill("df -h {{目录}}");
  await panel.getByLabel("参数 目录").fill("/srv");
  await panel.getByText("保存收藏").click();
  await page.getByLabel("命令名称").fill("查看磁盘");
  await page.getByRole("combobox", { name: /命令分组/ }).fill("巡检");
  await page.getByLabel("命令名称").click();
  await page.locator(".ant-modal:visible .ant-btn-primary").click();
  await expect(panel.locator("aside")).toContainText("巡检");
  await expect(panel.locator("aside")).toContainText("查看磁盘");
  expect(
    await page.evaluate(() => localStorage.getItem("ssh-commands-v1:app")),
  ).toBe("[1,2,3]");
  await panel.getByText(/日志节点/).click();
  await page
    .locator(".commands")
    .screenshot({ path: ".test-results/commands.png", animations: "disabled" });
  await page.getByTitle("深色模式").click();
  await panel.screenshot({
    path: ".test-results/commands-dark.png",
    animations: "disabled",
  });
  await panel.getByText("预览执行 · 2").click();
  await expect(page.locator(".ant-modal pre")).toHaveText("df -h /srv");
  expect((await calls(page)).some((c) => c.startsWith("ssh_batch"))).toBe(
    false,
  );
  await page.getByText("确认执行", { exact: true }).click();
  await expect.poll(() => calls(page)).toContain("ssh_batch:2:df -h /srv");
});

const node = (page: Page, name = "应用节点") =>
  page.locator(".resource-node").filter({ hasText: name });
const sessions = (page: Page) =>
  page.evaluate(
    () =>
      (window as any).sessions as {
        id: string;
        session: string;
        size: number[];
      }[],
  );
const activeTab = (page: Page) => page.locator(".op-session:visible");
async function checkFit(page: Page) {
  await expect
    .poll(async () =>
      activeTab(page)
        .locator(".ssh-pane")
        .evaluateAll(
          (panes) =>
            panes.length > 0 &&
            panes.every((pane) => {
              const screen = pane
                .querySelector(".xterm-screen")
                ?.getBoundingClientRect();
              const surface = pane
                .querySelector(".terminal-surface")!
                .getBoundingClientRect();
              const bottom = pane
                .querySelector(".console-box")!
                .getBoundingClientRect().bottom;
              return (
                !!screen &&
                screen.height > 0 &&
                screen.bottom <= surface.bottom + 0.5 &&
                screen.right <= surface.right + 0.5 &&
                screen.bottom < bottom &&
                surface.height - screen.height < 32
              );
            }),
        ),
    )
    .toBe(true);
}
test("每次双击新建一个 SSH 标签，Tab 独立，关闭只影响对应会话", async ({
  page,
}) => {
  await node(page).dblclick();
  await expect(activeTab(page)).toContainText("已连接");
  await expect(page.locator(".op-session")).toHaveCount(1);
  await node(page).dblclick();
  await expect(page.locator(".op-session")).toHaveCount(2);
  await expect(activeTab(page)).toContainText("已连接");
  await activeTab(page).getByTitle("新建终端 Tab").click();
  await expect(page.locator(".status")).toContainText("SSH 会话 3");
  const all = await sessions(page);
  expect(new Set(all.map((a) => a.session)).size).toBe(3);
  await page
    .locator(".tab")
    .filter({ hasText: "应用节点 · 2" })
    .locator(".close")
    .click();
  await expect(
    page.getByText("SSH 会话将断开", { exact: false }),
  ).toBeVisible();
  await page.locator(".ant-modal-confirm .ant-btn-primary").click();
  await expect(page.locator(".status")).toContainText("SSH 会话 2");
  expect(await page.evaluate(() => (window as any).closedSessions)).toEqual([
    all[1].session,
  ]);
  await page.locator(".tab").filter({ hasText: "应用节点" }).first().click();
  await checkFit(page);
  expect((await sessions(page)).length).toBe(3);
});
test("四分屏切换主机、工具跟随焦点，切换标签不重连，缩放不截底行", async ({
  page,
}) => {
  await node(page).dblclick();
  await checkFit(page);
  const initial = (await sessions(page))[0];
  const tab = activeTab(page);
  await tab.getByTitle("四分屏").click();
  const panes = tab.locator(".ssh-pane");
  await expect(panes).toHaveCount(4);
  await checkFit(page);
  const a = await panes.first().boundingBox(),
    b = await panes.nth(1).boundingBox(),
    c = await panes.nth(2).boundingBox();
  expect(b!.x).toBeGreaterThan(a!.x);
  expect(c!.y).toBeGreaterThan(a!.y);
  for (const [i, id] of ["ssh-1", "ssh-2", "ssh-0"].entries()) {
    const pane = panes.nth(i + 1);
    await pane.locator("select").selectOption(id);
    await pane.getByText("连接 SSH").click();
    await expect(pane).toContainText("已连接");
  }
  const connected = await sessions(page);
  expect(connected.map((x) => x.id)).toEqual([
    "ssh-0",
    "ssh-1",
    "ssh-2",
    "ssh-0",
  ]);
  expect(connected[0].size[1]).toBeLessThan(initial.size[1]);
  await checkFit(page);
  await tab.screenshot({
    path: ".test-results/ssh-grid.png",
    animations: "disabled",
  });
  await panes.nth(1).locator(".console-box").click();
  await expect(tab.locator(".ssh-head")).toContainText("server1.invalid");
  await tab.getByText("主机监控", { exact: true }).click();
  await expect(tab.locator(".monitor")).toContainText("worker");
  expect(await page.evaluate(() => (window as any).metrics.at(-1))).toBe(
    connected[1].session,
  );
  await checkFit(page);
  await page.setViewportSize({ width: 1000, height: 650 });
  await tab.getByTitle("增大字体").click();
  await checkFit(page);
  await tab.getByTitle("新建终端 Tab").click();
  await expect(page.locator(".status")).toContainText("SSH 会话 5");
  expect((await sessions(page)).at(-1)?.id).toBe("ssh-1");
  await page.locator(".tab").filter({ hasText: "应用节点" }).first().click();
  await checkFit(page);
  await node(page, "另一环境").click();
  await expect(tab.locator(".ssh-head")).toContainText("server2.invalid");
  await expect(page.locator(".op-session")).toHaveCount(2);
  await panes.nth(3).getByTitle("关闭此终端").click();
  await page.locator(".ant-modal-confirm .ant-btn-primary").click();
  await expect(panes).toHaveCount(3);
  await expect(page.locator(".status")).toContainText("SSH 会话 4");
  await checkFit(page);
});
test("监控按可见标签采样，收发同图，进程表头固定，适配深浅色", async ({
  page,
}) => {
  await node(page).dblclick();
  const tab = activeTab(page);
  await tab.getByText("主机监控", { exact: true }).click();
  const monitor = tab.locator(".monitor");
  await expect(monitor).toContainText("2 / 8 GiB");
  await expect(monitor).toContainText("60 / 100 GiB");
  await expect(monitor.locator(".cpu")).toContainText("30%", { timeout: 6000 });
  await expect(monitor.locator(".network path.curve")).toHaveCount(2);
  await monitor.locator(".processes").evaluate((el) => (el.scrollTop = 200));
  await expect(monitor.locator("th").first()).toHaveCSS("position", "sticky");
  await expect(monitor.locator("td").first()).toHaveCSS("text-align", "left");
  await expect(monitor.locator("td").nth(1)).toHaveCSS("text-align", "right");
  await monitor.locator(".processes").evaluate((el) => (el.scrollTop = 0));
  for (let i = 0; i < 12; i++) await monitor.getByTitle("刷新监控").click();
  await expect(monitor.locator(".cpu path.curve")).toHaveAttribute("d", / L /);
  await page.mouse.move(1, 1);
  await monitor.screenshot({
    path: ".test-results/monitor-light.png",
    animations: "disabled",
  });
  await page.getByTitle("深色模式").click();
  await monitor.screenshot({
    path: ".test-results/monitor-dark.png",
    animations: "disabled",
  });
  await tab.getByTitle("新建终端 Tab").click();
  const count = await page.evaluate(() => (window as any).metrics.length);
  await page.waitForTimeout(3250);
  expect(await page.evaluate(() => (window as any).metrics.length)).toBe(count);
});

test("未记住密码时双击只提示登录，取消不发起连接，再双击新开一页", async ({
  page,
}) => {
  await page.evaluate(() => {
    (window as any).hosts[0].hasKey = false;
  });
  await page.getByTitle("刷新项目资源").click();
  await node(page).dblclick();
  const prompt = page.locator(".ant-modal:visible");
  await expect(prompt).toContainText("连接 SSH");
  expect(await sessions(page)).toHaveLength(0);
  await prompt.locator("input[type=password]").fill("fixture");
  await prompt.locator(".ant-modal-close").click();
  await expect(prompt).toHaveCount(0);
  await node(page).dblclick();
  await expect(prompt.locator("input[type=password]")).toHaveValue("");
  await expect(page.locator(".op-session")).toHaveCount(2);
  expect(await sessions(page)).toHaveLength(0);
});
test("项目概览双击登录，滚屏最后一行在打开底栏、上下分屏及改变字号后仍可见", async ({
  page,
}) => {
  await page
    .locator(".op-row .op-grow")
    .filter({ hasText: "应用节点" })
    .dblclick();
  const tab = activeTab(page);
  await expect(tab).toContainText("已连接");
  await page.evaluate(() => {
    (window as any).live["ssh-0"].onmessage({
      data: Array.from(
        new TextEncoder().encode("line\r\n".repeat(110) + "last-prompt$ "),
      ),
    });
  });
  const bottom = async () => {
    await checkFit(page);
    await expect
      .poll(async () =>
        tab
          .locator(".xterm-rows")
          .first()
          .evaluate((rows) => {
            const rect = rows.lastElementChild?.getBoundingClientRect();
            const box = rows.closest(".console-box")!.getBoundingClientRect();
            return (
              !!rect &&
              rect.bottom <= box.bottom &&
              (rows.textContent || "").includes("last-prompt")
            );
          }),
      )
      .toBe(true);
  };
  await bottom();
  await tab.getByText("文件管理", { exact: true }).click();
  await bottom();
  await tab.getByTitle("上下分屏").click();
  await tab.getByTitle("增大字体").click();
  await bottom();
  await page.setViewportSize({ width: 1070, height: 720 });
  await bottom();
  await tab.screenshot({
    path: ".test-results/terminal-bottom.png",
    animations: "disabled",
  });
});

test("SSH 连接与重连动效随会话结束，减少动态效果时保留状态文字", async ({
  page,
}) => {
  await page.evaluate(() => {
    const w = window as any,
      ipc = w.__TAURI_INTERNALS__,
      invoke = ipc.invoke;
    ipc.invoke = async (cmd: string, args: any) => {
      if (cmd === "ssh_connect")
        await new Promise((resolve) => (w.resumeLogin = resolve));
      return invoke(cmd, args);
    };
  });
  await node(page).dblclick();
  const state = activeTab(page).locator(".session-state");
  await expect(state).toHaveText("正在连接");
  await expect(state.locator(".op-loader")).toHaveCSS("animation-name", "spin");
  await page.evaluate(() => (window as any).resumeLogin());
  await expect(state).toHaveText("已连接");
  await expect(state.locator(".op-loader")).toHaveCount(0);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.evaluate(() =>
    (window as any).live["ssh-0"].onmessage({ end: true }),
  );
  await expect(state).toContainText("后重连");
  await expect(state.locator(".op-loader")).toHaveCSS("animation-name", "none");
  await activeTab(page).getByText("取消重连").click();
  await expect(state).toHaveText("已断开");
});
