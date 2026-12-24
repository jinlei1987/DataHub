import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
const cwd = process.env.DATAHUB_TEST_RESOURCES || "src-tauri/resources";
for (const kind of [
  "mysql",
  "postgres",
  "dm",
  "kingbase",
  "gbase8a",
  "gbase8s",
  "gbase8c",
]) {
  const optional = !["mysql", "postgres"].includes(kind);
  test(
    "JDBC URL " + kind,
    { skip: optional && !existsSync(cwd + "/drivers/" + kind) },
    () => {
      const dir = "drivers/" + kind;
      const jars = readdirSync(cwd + "/" + dir).filter((file) =>
        file.endsWith(".jar"),
      );
      assert.equal(jars.length, 1);
      const inspected = spawnSync(
        "runtime/bin/java",
        ["-cp", "lib/*", "dev.datahub.jdbc.Bridge"],
        {
          cwd,
          input: JSON.stringify({
            action: "inspect",
            file: dir + "/" + jars[0],
          }),
          encoding: "utf8",
          timeout: 10000,
        },
      );
      const info = JSON.parse(inspected.stdout);
      assert.ok(
        info.driverClass && info.name && info.version,
        inspected.stdout,
      );
      const profile = {
        kind,
        host: "127.0.0.1",
        port: 1234,
        server: "instance",
        database: "example",
      };
      const { stdout, status } = spawnSync(
        "runtime/bin/java",
        ["-cp", "lib/*:drivers/" + kind + "/*", "dev.datahub.jdbc.Bridge"],
        {
          cwd,
          input: JSON.stringify({ action: "driver", profile }),
          encoding: "utf8",
          timeout: 10000,
        },
      );
      assert.equal(status, 0);
      assert.ok(JSON.parse(stdout).driver, stdout);
    },
  );
}
test("JDBC 在联网前拒绝危险命令", () => {
  for (const text of [
    "DROP TABLE foo",
    "DELETE FROM foo",
    "SELECT 1; DELETE FROM foo",
    "SELECT * INTO tmp FROM t",
    "SELECT custom_proc()",
    "SELECT nextval(1)",
    "WITH items AS (DELETE FROM demo RETURNING *) SELECT * FROM items",
    "EXPLAIN ANALYZE SELECT 1",
    "SELECT 'delete'; DROP TABLE demo",
    "SELECT $$update$$",
  ]) {
    const { stdout } = spawnSync(
      "runtime/bin/java",
      ["-cp", "lib/*:drivers/postgres/*", "dev.datahub.jdbc.Bridge"],
      {
        cwd,
        input: JSON.stringify({
          action: "query",
          profile: {
            kind: "postgres",
            host: "127.0.0.1",
            port: 1234,
            database: "example",
          },
          text,
        }),
        encoding: "utf8",
        timeout: 10000,
      },
    );
    assert.match(
      JSON.parse(stdout).error,
      /仅允许单条 SELECT|尚未开放该函数|美元引号/,
    );
  }
});
