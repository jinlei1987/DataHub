"""仅创建临时 Compose 项目和匿名测试数据，不连接已有服务。"""

import json
import os
import secrets
import subprocess as sp
import tempfile
import time
from typing import Any
from pathlib import Path

env = os.environ.copy()
env["OPS_KEY"] = secrets.token_hex(20)
env["COMPOSE_PROJECT_NAME"] = "dev-opshub-" + secrets.token_hex(5)
Path("docker").mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir="docker") as tmp:
    conf = Path(tmp) / "compose.yaml"
    conf.write_text("""services:
  dev-mysql:
    image: mysql:8.0
    tmpfs: [/var/lib/mysql]
    environment:
      MYSQL_ROOT_PASSWORD: ${OPS_KEY}
      MYSQL_DATABASE: verify
    ports: ["127.0.0.1::3306"]
  dev-postgres:
    image: postgres:16-alpine
    command: ["postgres","-c","shared_preload_libraries=pg_stat_statements"]
    tmpfs: [/var/lib/postgresql/data]
    environment:
      POSTGRES_PASSWORD: ${OPS_KEY}
      POSTGRES_DB: verify
    ports: ["127.0.0.1::5432"]
""")

    def compose(*args: str, input: str | None = None) -> str:
        return sp.check_output(
            ["docker", "compose", "-f", str(conf), *args],
            env=env,
            text=True,
            input=input,
            timeout=100,
        )

    def test(kind: str) -> None:
        mysql = kind == "mysql"
        service = "dev-" + kind
        port = int(
            compose("port", service, "3306" if mysql else "5432").strip().split(":")[-1]
        )

        def jdbc(action: str, text: str = "", **params: Any) -> dict[str, Any]:
            req = dict(
                profile=dict(
                    kind=kind,
                    username="root" if mysql else "postgres",
                    host="127.0.0.1",
                    database=params.pop("database", "verify"),
                    schema=params.pop("schema", ""),
                    port=port,
                ),
                action=action,
                password=env["OPS_KEY"],
                text=text,
                **params,
            )
            return json.loads(
                sp.check_output(
                    [
                        "runtime/bin/java",
                        "-cp",
                        f"lib/*:drivers/{kind}/*",
                        "dev.datahub.jdbc.Bridge",
                    ],
                    cwd="src-tauri/resources",
                    text=True,
                    input=json.dumps(req),
                    timeout=20,
                )
            )

        for _ in range(50):
            if "version" in jdbc("test"):
                break
            time.sleep(1)
        else:
            raise Exception("db start timeout")
        cmd = (
            ["sh", "-c", 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -uroot verify']
            if mysql
            else ["psql", "-U", "postgres", "verify", "-v", "ON_ERROR_STOP=1"]
        )

        def sql(query: str, db: str = "verify") -> str:
            query = ("use " + db + "; " if mysql else "\\connect " + db + "\n") + query
            return compose("exec", "-T", service, *cmd, input=query)

        sql("CREATE DATABASE otherdb;")
        sql(
            "CREATE TABLE example(id integer primary key); INSERT INTO example VALUES (42);",
            "otherdb",
        )
        assert "otherdb" in jdbc("catalog")["databases"]
        assert jdbc("query", "SELECT id FROM example", database="otherdb")["rows"] == [
            ["42"]
        ]
        assert "error" in jdbc("query", "SELECT id FROM example")
        if not mysql:
            sql(
                "CREATE SCHEMA team_a; CREATE SCHEMA teamxa; CREATE TABLE team_a.example (id integer); INSERT INTO team_a.example VALUES(23); CREATE TABLE teamxa.other_table (id integer);",
                "otherdb",
            )
            other = jdbc("catalog", database="otherdb", schema="team_a")
            assert (
                other["objects"] == ["team_a.example"] and "teamxa" in other["schemas"]
            )
            assert jdbc(
                "query", "SELECT id FROM example", database="otherdb", schema="team_a"
            )["rows"] == [["23"]]
            assert "error" in jdbc("catalog", database="otherdb", schema="missing")
        else:
            assert jdbc("catalog", database="otherdb")["objects"] == ["example"]
        print(kind, "scope OK", flush=True)

        def session(*steps: str, manual: bool = True) -> list:
            init = dict(
                profile=dict(
                    kind=kind,
                    username="root" if mysql else "postgres",
                    host="127.0.0.1",
                    port=port,
                    database="otherdb",
                ),
                password=env["OPS_KEY"],
                manual=manual,
            )
            requests = [init] + [
                dict(action=step.partition(" ")[0], sql=step.partition(" ")[2])
                for step in steps
            ]
            out = sp.check_output(
                [
                    "runtime/bin/java",
                    "-cp",
                    f"lib/*:drivers/{kind}/*",
                    "dev.datahub.jdbc.SqlSession",
                ],
                cwd="src-tauri/resources",
                text=True,
                input="\n".join(map(json.dumps, requests)) + "\n",
                timeout=30,
            )
            return list(map(json.loads, out.splitlines()))

        sql("CREATE TABLE pages(id integer primary key); INSERT INTO pages VALUES "
            + ",".join(f"({i})" for i in range(1001)), "otherdb")
        chunks = session("stream SELECT id FROM pages ORDER BY id", "next", "next", manual=False)
        assert [len(v["rows"]) for v in chunks] == [500, 500, 1]
        assert [v["more"] for v in chunks] == [True, True, False]
        assert [int(r[0]) for v in chunks for r in v["rows"]] == list(range(1001))
        exact = session("begin", "query SELECT id FROM pages WHERE id<1000 ORDER BY id", "next", "rollback")
        assert exact[1]["more"] and not exact[2]["more"] and len(exact[2]["rows"]) == 500
        sql("DROP TABLE pages", "otherdb")
        changes = session(
            "begin",
            "preview UPDATE example SET id=43 WHERE id=42;",
            "apply",
            "query SELECT id FROM example",
            "rollback",
            "query SELECT id FROM example",
        )
        assert (
            len(changes) == 6
            and changes[1]["rows"] == 1
            and changes[3]["rows"] == [["43"]]
            and changes[5]["rows"] == [["42"]]
        ), changes
        assert "error" in session("preview DELETE FROM example")[0]
        assert (
            "error"
            in session("preview DELETE FROM example WHERE id=42; DELETE FROM example")[
                0
            ]
        )
        assert (
            "error" in session("preview ALTER TABLE example ADD COLUMN temp integer")[0]
        )
        assert session(
            "preview INSERT INTO example (id) VALUES (43),(44)", "apply", "commit"
        )[-1].get("committed")
        assert (
            session(
                "preview DELETE FROM example WHERE id in (43,44)", "apply", manual=False
            )[-1].get("written")
            == 2
        )
        assert (
            session(
                "preview CREATE TABLE scratch (id int primary key)",
                "apply",
                manual=False,
            )[-1].get("written")
            == 0
        )
        assert jdbc("query", "SELECT id FROM example", database="otherdb")["rows"] == [
            ["42"]
        ]
        with sp.Popen(
            [
                "runtime/bin/java",
                "-cp",
                f"lib/*:drivers/{kind}/*",
                "dev.datahub.jdbc.SqlSession",
            ],
            cwd="src-tauri/resources",
            text=True,
            stdin=sp.PIPE,
            stdout=sp.PIPE,
        ) as worker:

            def send(**data: Any) -> None:
                worker.stdin.write(json.dumps(data) + "\n")
                worker.stdin.flush()

            send(
                profile=dict(
                    kind=kind,
                    username="root" if mysql else "postgres",
                    host="127.0.0.1",
                    port=port,
                    database="otherdb",
                ),
                password=env["OPS_KEY"],
                manual=False,
            )
            send(action="preview", sql="DELETE FROM example WHERE id>=42")
            assert json.loads(worker.stdout.readline())["rows"] == 1
            sql("UPDATE example SET id=45 WHERE id=42;", "otherdb")
            send(action="apply")
            assert "error" in json.loads(worker.stdout.readline())
            assert jdbc("query", "SELECT id FROM example", database="otherdb")[
                "rows"
            ] == [["45"]]
        print(kind, "transaction checks passed")
        if env.get("TEST_SCOPE_ONLY") == "1":
            return
        serial = "int auto_increment" if mysql else "serial"
        binary = "blob" if mysql else "bytea"
        literal = "X'00ff'" if mysql else "decode('00ff','hex')"
        sql(f"""create database restored; create database emptycopy;
  create table parents(id {serial} primary key,label varchar(50) default 'a''b', price decimal(16,4), content {binary}, at_time timestamp default current_timestamp);
  create table children(id int primary key,pid int, constraint fk_p foreign key(pid) references parents(id));
  create index idx_label on parents(label);
  insert into parents(id,label,price,content) values (3,'测试',12.3456,{literal}),(5,null,0,null);
  insert into children values(1,3);""")
        path = Path(tmp).resolve() / kind

        def run(
            action: str, db: str = "verify", ok: bool = True, **options: Any
        ) -> dict[str, Any]:
            request = dict(
                action=action,
                profile=dict(
                    kind=kind,
                    username="root" if mysql else "postgres",
                    host="127.0.0.1",
                    database=db,
                    port=port,
                ),
                password=env["OPS_KEY"],
                passphrase=env["OPS_KEY"][5:],
                mode="both",
                path=str(path),
            )
            request.update(options)
            data = json.dumps(request) + "\n"
            output = sp.check_output(
                [
                    "runtime/bin/java",
                    "-cp",
                    f"lib/*:drivers/{kind}/*",
                    "dev.datahub.jdbc.Backup",
                ],
                cwd="src-tauri/resources",
                text=True,
                input=data,
                timeout=40,
            )
            assert env["OPS_KEY"][5:] not in output
            response = json.loads(output.splitlines()[-1])
            assert ("result" in response) == ok, (action, db, response.get("error"))
            return response.get("result", {})

        assert len(run("list")["tables"]) == 2
        run("backup", ok=False, tables=["children" if mysql else "public.children"])
        for mode in ["both", "schema", "data"]:
            target = "restored" if mode == "both" else "emptycopy"
            assert run("backup", mode=mode)["rows"] == (0 if mode == "schema" else 3)
            original = path.read_bytes()
            assert b"parents" not in original
            run("preview", target, False, passphrase=secrets.token_hex(20))
            changed = bytearray(original)
            changed[-17] ^= 1
            path.write_bytes(changed)
            run("preview", target, False)
            path.write_bytes(original[:-1])
            run("preview", target, False)
            path.write_bytes(original)
            digest = run("preview", target)["digest"]
            run("restore", target, False, digest="changed")
            assert run("restore", target, digest=digest)["rows"] == (
                0 if mode == "schema" else 3
            )
            run("preview", target, False)
            if mode != "schema":
                assert "12.3456" in sql("select price from parents where id=3;", target)
                binary_check = "hex(content)" if mysql else "encode(content,'hex')"
                assert (
                    "00ff"
                    in sql(
                        f"select {binary_check} from parents where id=3;", target
                    ).lower()
                )
                assert "1" in sql(
                    "select count(*) from parents where id=5 and label is null and content is null;",
                    target,
                )
                sql("insert into parents(label) values('next');", target)
                assert "next" in sql("select label from parents where id=6;", target)
            path.unlink()
            print(kind, mode, "OK", flush=True)
        # 使用隔离容器中已有的官方工具，测试二进制管道及两种归档格式。
        dump = (
            [
                "sh",
                "-c",
                'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysqldump --no-defaults --protocol=TCP --single-transaction --quick --skip-add-drop-table --no-tablespaces --set-gtid-purged=OFF --host=127.0.0.1 --port=3306 --user=root -- verify',
            ]
            if mysql
            else [
                "pg_dump",
                "--no-password",
                "--format=custom",
                "--username=postgres",
                "--dbname=verify",
            ]
        )
        raw = sp.check_output(
            ["docker", "compose", "-f", str(conf), "exec", "-T", service, *dump],
            env=env,
            timeout=45,
        )
        req = dict(
            action="native",
            format="sql" if mysql else "dump",
            path=str(path),
            passphrase=env["OPS_KEY"][5:],
        )
        reply = sp.check_output(
            ["runtime/bin/java", "-cp", "lib/*", "dev.datahub.jdbc.Backup"],
            input=json.dumps(req).encode() + b"\n" + raw,
            cwd="src-tauri/resources",
            timeout=45,
        )
        assert json.loads(reply)["result"]["bytes"] == len(raw)
        check = run("inspect")
        output = path.with_suffix(".decoded")
        run("extract", output=str(output), digest=check["digest"])
        assert output.read_bytes() == raw
        print(kind, "native OK", flush=True)
        if not mysql and env.get("TEST_SSH") == "1":
            sp.run(
                ["uv", "run", "tests/ssh-fixture.py"],
                env={
                    **env,
                    "OPSHUB_FIXTURE_PG_PORT": str(port),
                    "OPSHUB_FIXTURE_PG_PASSWORD": env["OPS_KEY"],
                    "RUST_TEST_THREADS": "1",
                },
                check=True,
            )

    try:
        compose("up", "-d", "--pull", "never")
        for kind in ["postgres", "mysql"]:
            test(kind)
    finally:
        compose("down", "--volumes")
