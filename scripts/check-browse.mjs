import { spawnSync } from "node:child_process";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
const table = "dh_grid_" + randomUUID().replaceAll("-", "").slice(0, 12);
for (const kind of ["mysql", "postgres"]) {
  const my = kind === "mysql",
    password =
      process.env[my ? "DATAHUB_TRANSFER_MYSQL" : "DATAHUB_TRANSFER_PG"];
  assert(password);
  const args = my
    ? [
        "dev-transfer-mysql",
        "sh",
        "-c",
        'MYSQL_PWD="$MYSQL_PASSWORD" exec mysql -u transfer_lab transfer_lab',
      ]
    : [
        "dev-transfer-pg",
        "psql",
        "-q",
        "-v",
        "ON_ERROR_STOP=1",
        "-U",
        "transfer_lab",
        "-d",
        "transfer_lab",
      ];
  const seed = spawnSync("docker", ["exec", "-i", ...args], {
    input:
      "CREATE TABLE " +
      table +
      "(tenant INT,id INT,label VARCHAR(40), PRIMARY KEY(tenant,id)); INSERT INTO " +
      table +
      " VALUES " +
      Array.from(
        { length: 1003 },
        (_, i) => "(" + (i % 2) + "," + Math.floor(i / 2) + ",'item" + i + "')",
      ).join(",") +
      ";",
    encoding: "utf8",
  });
  assert.equal(seed.status, 0, seed.stderr);
  const profile = {
    kind,
    host: "127.0.0.1",
    port: my ? 23306 : 25432,
    username: "transfer_lab",
    database: "transfer_lab",
  };
  const call = (action, req) => {
    const proc = spawnSync(
      "runtime/bin/java",
      ["-cp", "lib/*:drivers/" + kind + "/*", "dev.datahub.jdbc.Bridge"],
      {
        cwd: "src-tauri/resources",
        timeout: 20000,
        input: JSON.stringify({
          profile,
          password,
          action,
          text: typeof req === "string" ? req : JSON.stringify(req),
        }),
        encoding: "utf8",
      },
    );
    const out = JSON.parse(proc.stdout);
    assert(!out.error, out.error);
    return out;
  };
  const object = my ? table : "public." + table;
  const page = (page, filters = []) =>
    call("browse", {
      object,
      page,
      size: 50,
      count: true,
      sorts: [{ j: 1, desc: false }],
      filters,
    });
  const first = page(1);
  assert.equal(first.total, 1003);
  assert.equal(first.versions.length, 50);
  assert(first.stable);
  const next = page(2),
    last = page(21);
  assert.equal(
    new Set([...first.rows, ...next.rows].map((r) => r[2])).size,
    100,
  );
  assert.equal(last.rows.length, 3);
  assert.equal(last.rows.at(-1)[2], "item1002");
  assert.equal(
    page(1, [{ col: "label", op: "=", value: "item898" }]).rows[0][2],
    "item898",
  );
  assert(call("metadata", object).indexes.length >= 2);
  assert.equal(
    call("query", "SELECT 'update' AS action_name").rows[0][0],
    "update",
  );
  const multi = call("script", {
    sql: [
      "WITH items AS (SELECT 33 AS n) SELECT n FROM items",
      "SELECT ? AS label",
      "EXPLAIN SELECT 1",
    ],
    args: [[], ["a'; SELECT 2; --"], []],
  });
  assert.equal(multi.results[0].rows[0][0], "33");
  assert.equal(multi.results[1].rows[0][0], "a'; SELECT 2; --");
  assert.ok(multi.results[2].rows.length);
  console.log(kind, "分页、排序、筛选、元数据、字符串通过");
}
