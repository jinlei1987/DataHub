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
              "load 0.12 0.35 0.42",
              "io vda 1024 1024",
              "mount 1048576 524288 /data",
              "24 3.1 1.2 S 8192 00:02 worker",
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
          if (cmd === "ssh_transfer_control") {
            actions.push(a.action);
            if (a.action === "cancel")
              (window as any).resolveJob?.({
                bytes: 24,
                completed: 0,
                cancelled: true,
              });
            return;
          }
          if (cmd === "ssh_transfer") {
            actions.push(a.request?.action ?? "retry");
            if ((window as any).hold && a.request) {
              if (a.request.name === "app.txt") throw new Error("模拟网络断开");
              a.output.onmessage({
                phase: "running",
                current: "logs/worker.log",
                bytes: 24,
                total: 64,
                count: 3,
                completed: 1,
              });
              return new Promise((resolve) => {
                (window as any).resolveJob = resolve;
              });
            }
            return { bytes: 64, completed: 1, cancelled: false };
          }
          if (cmd === "ssh_host") {
            actions.push("host:" + a.action + ":" + a.unit);
            if (a.action === "journal")
              return { output: "sample ready\npassword=must-hide" };
            if (a.action === "processUnit")
              return { name: "worker", service: "worker.service" };
            if (a.action === "processes")
              return {
                rows: [
                  {
                    pid: 24,
                    name: "worker",
                    parent: 1,
                    user: "demo",
                    state: "S",
                    threads: 2,
                    cpu: 0.6,
                    rss: 2048,
                    started: 100,
                    key: "24:100:60",
                  },
                ],
              };
            if (a.action === "processPorts") return ["tcp 127.0.0.1:9090"];
            if (a.action === "services")
              return {
                output:
                  "worker.service loaded active running Worker\n=files=\nworker.service enabled enabled",
              };
            if (a.action === "ports")
              return {
                output:
                  'tcp LISTEN 0 256 127.0.0.1:9090 0.0.0.0:* users:(("worker",pid=24,fd=7))',
              };
            return { code: 0 };
          }
          if (cmd === "ssh_files") {
            if (a.request.action === "tail")
              return {
                lines: ["worker online", "ERROR sample", "token=must-hide"],
              };
            const r = a.request;
            actions.push(r.action);
            if (r.action === "history")
              return r.offset
                ? { before: 0, lines: ["2026-01-01 09:00 old"] }
                : {
                    before: 34,
                    lines: ["2026-01-01 09:05 recent", "secret=must-hide"],
                  };
            if (r.action === "search")
              return {
                hits: [{ remote: "/srv/etc", name: "app.txt", line: 2 }],
                skipped: 0,
              };
            if (r.action === "list" && r.remote === "/srv/etc")
              return {
                path: r.remote,
                rows: [
                  {
                    name: "app.txt.opshub-11111111-1111-1111-1111-111111111111.bak",
                    size: 9,
                  },
                ],
              };
            if (r.action === "read" && r.name.endsWith(".bak"))
              return { text: "old-version" };
            if (r.action === "choose" || r.action === "local")
              return {
                path: "",
                root: "工作目录",
                rootId: "mock-root",
                rows: [{ name: "note.txt", dir: false, size: 64 }],
              };
            if (r.action === "list")
              return {
                path: r.remote || "/srv",
                rows: [
                  { name: "app.txt", dir: false, size: 600, mode: "644" },
                  { name: "logs", dir: true, mode: "755" },
                ],
              };
            if (r.action === "read") return { text: "示例文本", version: "v1" };
            if (r.action === "save") {
              if ((window as any).conflict)
                throw new Error("远端内容已变化，请重新打开文件");
              return { backup: "app.txt.bak" };
            }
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
  await expect(page.locator(".transfer-center")).toContainText("已完成");
  await page.getByText("文件管理", { exact: true }).click();
  await page.getByTitle("在线编辑").click();
  await page.locator(".file-editor .view-lines").click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("修改后");
  await expect(page.getByText("未保存", { exact: true })).toBeVisible();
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

test("多选文件及目录，切换面板后暂停、继续、取消和单独重试", async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    (window as any).hold = true;
  });
  await page.getByText("文件管理", { exact: true }).click();
  await page.getByText("选择文件夹").click();
  const pane = page.locator(".file-pane").last();
  await pane.getByLabel("全选远端").check();
  await pane.locator(".bulk").click();
  await expect(page.locator(".ant-modal-confirm")).toContainText("下载 2 项");
  expect(await calls(page)).not.toContain("download");
  await page.locator(".ant-modal-confirm .ant-btn-primary").click();
  const center = page.locator(".transfer-center");
  await expect(center).toContainText("37%");
  await expect(center).toContainText("模拟网络断开");
  await center.getByTitle("暂停传输").click();
  await expect(center).toContainText("已暂停");
  await page.getByText("文件管理", { exact: true }).click();
  await page.getByRole("button", { name: /传输任务/ }).click();
  await expect(center).toContainText("已暂停");
  await center.getByTitle("继续传输").click();
  await expect(center).toContainText("传输中");
  await page.screenshot({
    path: ".test-results/transfer-center.png",
    animations: "disabled",
  });
  await center.getByTitle("重试传输").click();
  await page
    .locator(".ant-modal-confirm .ant-btn-primary:visible")
    .last()
    .click();
  await expect(center).toContainText("已完成");
  await center.getByTitle("取消传输").click();
  await page
    .locator(".ant-modal-confirm .ant-btn-primary:visible")
    .last()
    .click();
  await expect(center).toContainText("已取消");
  expect(await calls(page)).toEqual(
    expect.arrayContaining(["pause", "resume", "retry", "cancel"]),
  );
  await center.getByText("清理已结束").click();
  await expect(center).toContainText("尚无任务");
});

test("文件筛选、创建目录和改名确认", async ({ page }) => {
  await open(page);
  await page.getByText("文件管理", { exact: true }).click();
  await page.getByLabel("筛选远端").fill("APP");
  await expect(page.locator(".file-row")).toHaveCount(1);
  await page.getByTitle("更多文件操作").click();
  await page.getByText("重命名", { exact: true }).click();
  await page.getByLabel("目标名称或目录").fill("app-new.txt");
  expect(await calls(page)).not.toContain("rename");
  await page.getByText("确认重命名").click();
  await expect.poll(() => calls(page)).toContain("rename");
  await page.getByTitle("新建目录").click();
  await page.getByLabel("目标名称或目录").fill("configs");
  await page.getByText("确认新建目录").click();
  await expect.poll(() => calls(page)).toContain("mkdir");
});

test("编辑器对比与快捷保存，远端冲突和断线保留草稿", async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    (window as any).conflict = true;
  });
  await page.getByText("文件管理", { exact: true }).click();
  await page.getByTitle("在线编辑").click();
  await page.locator(".file-editor .view-lines").click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("修改后的草稿");
  await page.getByText("对比修改", { exact: true }).click();
  await expect(page.locator(".file-editor .monaco-diff-editor")).toContainText(
    "修改后的草稿",
  );
  await page.screenshot({
    path: ".test-results/ssh-editor.png",
    animations: "disabled",
  });
  await page.getByText("返回编辑", { exact: true }).click();
  await page.locator(".file-editor .view-lines").click();
  await page.keyboard.press("ControlOrMeta+s");
  await page.getByText("备份并保存").click();
  await expect(page.locator(".file-editor")).toContainText("远端内容已变化");
  await page.evaluate(() =>
    (window as any).live["ssh-0"].onmessage({ end: false }),
  );
  await expect(page.locator(".file-editor")).toContainText("原会话已断开");
  await expect(page.locator(".file-editor .view-lines")).toContainText(
    "修改后的草稿",
  );
  await expect(
    page.locator(".ant-modal-footer .ant-btn-primary"),
  ).toBeDisabled();
  await page.locator(".ant-modal-close").click();
  await page.getByText("放弃修改", { exact: true }).click();
  await expect(page.locator(".file-editor")).toHaveCount(0);
});

test("日志按会话跟踪、主机明细与服务确认", async ({ page }) => {
  await node(page).dblclick();
  const tab = activeTab(page);
  await tab.getByText("实时日志", { exact: true }).click();
  const input = tab.getByPlaceholder("远端日志绝对路径");
  for (const name of ["one", "two"]) {
    await input.fill("/var/log/" + name + ".log");
    await input.press("Enter");
  }
  await expect(tab.locator("pre")).toHaveCount(2);
  await expect(tab.locator("pre").first()).toContainText("worker online");
  await expect(tab).not.toContainText("must-hide");
  await tab.getByPlaceholder("搜索日志").fill("online");
  await expect(tab.locator("mark")).toHaveCount(2);
  await tab.getByText("暂停", { exact: true }).click();
  await tab.getByText("主机监控", { exact: true }).click();
  await expect(tab.locator(".monitor")).toContainText("8 MiB");
  await tab.getByText("磁盘 I/O").click();
  await expect(tab.locator(".monitor")).toContainText("/data");
  await tab.getByText("服务与端口").click();
  await tab.getByText("重启", { exact: true }).click();
  await page.locator(".ant-modal").getByRole("button").first().click();
  expect(await calls(page)).not.toContain("host:restart:worker.service");
  await tab.getByText("监听端口").click();
  await expect(tab).toContainText("127.0.0.1:9090");
});
test("目录报告跟随、收藏、删除取消、进程详情与结束取消", async ({ page }) => {
  await node(page).dblclick();
  const tab = activeTab(page);
  await tab.getByText("文件管理", { exact: true }).click();
  await expect(tab.getByLabel("远端路径")).toHaveValue("/srv");
  await page.evaluate(() =>
    (window as any).live["ssh-0"].onmessage({
      data: Array.from(
        new TextEncoder().encode("\x1b]7;file://localhost/var/lib\x07"),
      ),
    }),
  );
  await expect(tab.getByLabel("远端路径")).toHaveValue("/var/lib");
  await tab.getByTitle("目录收藏与联动").click();
  await page.getByText("收藏当前目录").click();
  await tab.getByTitle("目录收藏与联动").click();
  await expect(page.getByText("★ /var/lib")).toBeVisible();
  await page.getByText("★ /var/lib").click();
  await tab.getByLabel("选择 app.txt").check();
  await tab.getByText("删除", { exact: true }).click();
  await expect(page.locator(".ant-modal")).toContainText("app.txt");
  await page.locator(".ant-modal .ant-modal-close").click();
  expect(await calls(page)).not.toContain("trash");
  await tab.getByText("主机监控", { exact: true }).click();
  await tab.getByText("进程管理", { exact: true }).click();
  await tab.getByText("worker", { exact: true }).click();
  await expect(tab.locator(".process-list footer")).toContainText("9090");
  await tab.getByText("结束进程", { exact: true }).click();
  await page.locator(".ant-modal-confirm button").first().click();
  expect(await calls(page)).not.toContain("host:terminate:24:100:60");
  await tab.getByText("实时日志", { exact: true }).click();
  const path = tab.getByPlaceholder("远端日志绝对路径");
  await path.fill("/var/log/test.log");
  await path.press("Enter");
  await tab.getByPlaceholder("搜索日志").fill("err.r");
  await tab.getByText("正则", { exact: true }).click();
  await expect(tab.locator(".logs .bad mark")).toHaveText("ERROR");
  await tab.getByText("上下文 ±2").click();
  await expect(tab.locator(".logs pre")).toContainText("online");
});

test("历史日志向前翻页并按时间筛选，端口定位服务日志", async ({ page }) => {
  await open(page);
  const tab = activeTab(page);
  await tab.getByText("实时日志", { exact: true }).click();
  const path = tab.getByPlaceholder("远端日志绝对路径");
  await path.fill("/srv/worker.log.gz");
  await path.press("Enter");
  const log = page.locator("pre.archive");
  await expect(log).toContainText("recent");
  await expect(log).not.toContainText("must-hide");
  await page.getByText("加载更早").click();
  await expect(log).toContainText("old");
  await page.getByLabel("日志开始时间").fill("2026-01-01T09:01");
  await expect(log).not.toContainText("old");
  await expect(log).toContainText("recent");
  await page.locator(".ant-modal:visible .ant-modal-close").click();
  await tab.getByText("主机监控", { exact: true }).click();
  await tab.getByText("服务与端口").click();
  await tab.getByText("监听端口").click();
  await tab.getByText("进程与服务日志").click();
  const journal = page.locator(".ant-modal:visible");
  await expect(journal).toContainText("sample ready");
  await expect(journal).not.toContainText("must-hide");
  expect(await calls(page)).toContain("host:journal:worker.service");
});

test("递归搜索命中子目录，选择历史备份只打开差异", async ({ page }) => {
  await open(page);
  await page.getByText("文件管理", { exact: true }).click();
  await page.getByTitle("递归搜索").click();
  await page.locator(".ant-modal select").selectOption("content");
  const field = page.getByPlaceholder("输入搜索词");
  await field.fill("demo");
  await field.press("Enter");
  await page.getByText("/srv/etc/app.txt · 第 2 行").click();
  await page.getByText("历史版本", { exact: true }).click();
  await page.getByTitle(/app\.txt\.opshub-.*\.bak/).click();
  await expect(page.locator(".file-editor .monaco-diff-editor")).toContainText(
    "old-version",
  );
  expect(await calls(page)).not.toContain("restoreVersion");
});
