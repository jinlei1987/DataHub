import { test, expect } from "@playwright/test";
test("旧项目首次设置，重复访问复用解锁，重开后错误密码不能访问", async ({
  page,
}) => {
  await page.addInitScript(() => {
    let unlocked = false;
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args: any) => {
          if (cmd === "inventory")
            return {
              profiles: [
                {
                  id: "db",
                  remembered: true,
                  profile: {
                    kind: "mysql",
                    database: "sample",
                    name: "演练库",
                    host: "localhost",
                    username: "test",
                    port: 3306,
                    env: "local",
                  },
                },
              ],
              drivers: ["mysql"],
            };
          if (cmd === "project_status")
            return {
              configured: !!sessionStorage.getItem("configured"),
              unlocked,
            };
          if (cmd === "project_access") {
            if (args.migrate) throw "不能默认导入";
            if (args.password !== "fixture-project") throw "项目密码错误";
            sessionStorage.setItem("configured", "1");
            unlocked = true;
            return 0;
          }
          if (cmd === "execute") {
            if (!unlocked) throw "PROJECT_LOCKED:";
            return {
              objects: ["sample_table"],
              version: "fixture",
              paging: true,
            };
          }
        },
      },
    });
  });
  await page.goto("/");
  const db = page.getByTitle("演练库", { exact: true });
  await db.click();
  const pass = page.getByLabel("项目密码", { exact: true });
  await pass.fill("fixture-project");
  await page.getByLabel("确认项目密码").fill("incorrect");
  await page.getByText("设置并解锁", { exact: true }).click();
  await expect(page.locator(".ant-modal").getByRole("alert")).toContainText(
    "不一致",
  );
  await page.getByLabel("确认项目密码").fill("fixture-project");
  await page.getByText("设置并解锁", { exact: true }).click();
  await expect(pass).toBeHidden();
  await db.click();
  await expect(pass).toBeHidden();
  await page.reload();
  await db.click();
  await pass.fill("incorrect");
  await pass.press("Enter");
  await expect(page.locator(".ant-modal").getByRole("alert")).toContainText(
    "项目密码错误",
  );
  await pass.fill("fixture-project");
  await pass.press("Enter");
  await expect(pass).toBeHidden();
  await page.getByTitle("项目密码与锁定").click();
  await expect(page.getByText("当前项目已解锁")).toBeVisible();
  await page.getByText("锁定全部项目").click();
  await expect(page.getByText("锁定并重启")).toBeVisible();
});
