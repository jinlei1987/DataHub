use super::*;
use std::env;
fn profile(kind: &str, port: u16) -> Profile {
    Profile {
        bastion: None,
        tunnel: None,
        name: kind.into(),
        kind: kind.into(),
        env: "dev".into(),
        host: "127.0.0.1".into(),
        port,
        database: "test".into(),
        schema: String::new(),
        username: String::new(),
        server: String::new(),
        tls: false,
        driver_id: String::new(),
    }
}
pub(crate) fn service() -> Service {
    let db = Repository(env::temp_dir().join(format!("datahub-{}.sqlite", uuid::Uuid::new_v4())));
    Service {
        links: Default::default(),
        pool: Default::default(),
        db,
        credentials: Default::default(),
        drivers: Default::default(),
        root: env::var_os("DATAHUB_TEST_RESOURCES")
            .map(Into::into)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources")
            }),
        transfer: Default::default(),
        bin: Default::default(),
        running: Default::default(),
        sessions: Default::default(),
    }
}
#[test]
fn validate_inputs() {
    let mut p = profile("mysql", 3306);
    assert!(p.validate().is_ok());
    p.host = "localhost/?param=x".into();
    assert!(p.validate().is_err());
    p.host = "127.0.0.1".into();
    p.kind = "../pg".into();
    assert!(p.validate().is_err());
    let mut p = profile("redis", 6379);
    p.database = "-1".into();
    assert!(p.validate().is_err());
    p.database = "0".into();
    assert!(p.validate().is_ok());
}
#[test]
fn local_storage() {
    let repo = service().db;
    repo.init().unwrap();
    repo.init().unwrap();
    let id = repo.insert(&profile("mysql", 3306), None).unwrap();
    assert_eq!(repo.list().unwrap().len(), 1);
    assert!(!repo.list().unwrap()[0].to_string().contains("password"));
    assert!(!repo.get(&id).unwrap().1);
    repo.remove(&id).unwrap();
    assert!(repo.list().unwrap().is_empty());
    assert!(repo.get(&id).is_err());
    std::fs::remove_file(repo.0).unwrap();
}
#[test]
fn environment_labels_keep_the_same_endpoint_and_authentication() {
    let svc = service();
    svc.db.init().unwrap();
    for label in ["local", "dev", "prod"] {
        let mut p = profile("postgres", 25432);
        p.env = label.into();
        let id = svc.db.insert(&p, None).unwrap();
        assert_eq!(svc.endpoint(&id).err().as_deref(), Some("需要重新认证"));
        svc.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), "fixture".into());
        let (saved, _) = svc.endpoint(&id).unwrap();
        assert_eq!(saved.env, label);
        assert_eq!(saved.host, p.host);
        assert_eq!(saved.port, p.port);
        assert_eq!(saved.database, p.database);
    }
    std::fs::remove_file(svc.db.0).unwrap();
}
#[tokio::test]
#[ignore = "需要本机 dev 数据库环境"]
async fn verify_local_services() {
    let svc = service();
    let config = |key: &str| {
        env::var(format!("DATAHUB_TEST_{key}")).expect("请通过独立测试环境变量传递所需参数")
    };
    for (kind, port, user, db, sql) in [
        (
            "mysql",
            3306,
            config("MYSQL_USER"),
            "information_schema",
            "SELECT 42 AS n",
        ),
        (
            "postgres",
            5432,
            "datahub_reader".into(),
            "datahub",
            "SELECT 42 AS n",
        ),
        ("dm", 5236, "SYSDBA".into(), "", "SELECT 42 AS n FROM dual"),
        ("redis", 6379, String::new(), "0", "__datahub_read_probe__"),
        (
            "mongo",
            27017,
            config("MONGO_USER"),
            "datahub_probe",
            "probe\n{}",
        ),
    ] {
        let mut p = profile(kind, port);
        p.database = db.into();
        p.username = user;
        let pass = config(&kind.to_ascii_uppercase());
        svc.run(&p, &pass, "test", "")
            .await
            .unwrap_or_else(|e| panic!("{kind} test {e}"));
        let result = svc
            .run(&p, &pass, "query", sql)
            .await
            .unwrap_or_else(|e| panic!("{kind} query {e}"));
        if JDBC.contains(&kind) {
            assert_eq!(result["rows"][0][0], "42");
            assert!(svc.run(&p, &pass, "catalog", "").await.unwrap()["objects"].is_array());
        } else {
            assert!(result["rows"].is_array())
        }
        eprintln!("{kind} OK");
    }
}

#[test]
fn recycle_boundaries() {
    let svc = service();
    svc.db.init_bin().unwrap();
    let vault = &svc.bin.vault;
    vault.init_key(&[17; 32]).unwrap();
    let original = vault::Snapshot {
        edit: None,
        name: "example-key".into(),
        value: vec![42, 0, 255],
        ttl: -1,
    };
    let mut blob = vault.seal("owner:item", &original).unwrap();
    assert!(!blob.windows(11).any(|chunk| chunk == b"example-key"));
    assert!(vault.open("another:item", blob.clone()).is_err());
    assert_eq!(
        vault.open("owner:item", blob.clone()).unwrap().value,
        original.value
    );
    blob[0] ^= 1;
    assert!(vault.open("owner:item", blob.clone()).is_err());
    svc.db.stage("item", "owner", &blob).unwrap();
    svc.db.mark_deleted("item").unwrap();
    let rows = svc.db.records().unwrap();
    let at = rows[0]["created"].as_i64().unwrap();
    assert_eq!(rows[0]["expires"], at + 168 * 3600);
    svc.db.expire(at + 168 * 3600 - 1).unwrap();
    assert!(svc.db.has_copies("owner").unwrap());
    svc.db.expire(at + 168 * 3600).unwrap();
    assert!(!svc.db.has_copies("owner").unwrap());
    assert!(svc.db.read_copy("item").is_err());
    let empty: bool = rusqlite::Connection::open(&svc.db.0)
        .unwrap()
        .query_row(
            "SELECT payload IS NULL FROM dh_recycle WHERE id='item'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(empty);
    std::fs::remove_file(svc.db.0).unwrap();
    let mut p = profile("redis", 26389);
    p.database = "0".into();
    for label in ["local", "dev", "prod"] {
        p.env = label.into();
        assert!(recycle::check_target(&p, "a").is_ok());
        for key in ["", "*", "foo?", "a\nb"] {
            assert!(recycle::check_target(&p, key).is_err());
        }
    }
}
#[tokio::test]
#[ignore = "仅对隔离的 dev-redis-guard 生成随机短期键"]
async fn redis_recycle_cycle() {
    let svc = service();
    svc.db.init().unwrap();
    svc.db.init_bin().unwrap();
    svc.bin.vault.init_key(&[27; 32]).unwrap();
    let mut p = profile("redis", 26389);
    p.database = "0".into();
    // 仅修改连接标签，仍使用本机隔离实例。
    p.env = "prod".into();
    let pass = env::var("DATAHUB_GUARD_PASSWORD").unwrap();
    assert!(!pass.is_empty());
    let id = svc.db.insert(&p, None).unwrap();
    svc.sessions
        .lock()
        .unwrap()
        .insert(id.clone(), pass.clone());
    let (mut conn, _lease) = adapters::redis_connection(&svc, &p, &pass).await.unwrap();
    let key = format!("datahub:test:{}", uuid::Uuid::new_v4());
    let list = format!("datahub:list:{}", uuid::Uuid::new_v4());
    redis::cmd("EVAL").arg("if redis.call('EXISTS',KEYS[1])==1 then return 0 end for i=1,31 do redis.call('RPUSH',KEYS[1],tostring(i)) end return redis.call('EXPIRE',KEYS[1],120)").arg(1).arg(&list).query_async::<i32>(&mut conn).await.unwrap();
    let page = crate::redis_value::content(&mut conn, &list, 0, "list")
        .await
        .unwrap();
    assert_eq!(page["next"], "30");
    let last = crate::redis_value::content(&mut conn, &list, 30, "list")
        .await
        .unwrap();
    assert_eq!(last["rows"], json!(["31"]));
    let skey = format!("datahub:value:{}", uuid::Uuid::new_v4());
    redis::cmd("SET")
        .arg(&skey)
        .arg("old")
        .arg("EX")
        .arg(120)
        .arg("NX")
        .query_async::<String>(&mut conn)
        .await
        .unwrap();
    let expires = redis::cmd("PEXPIRETIME")
        .arg(&skey)
        .query_async::<i64>(&mut conn)
        .await
        .unwrap();
    let edit = || crate::redis_value::Change {
        name: skey.clone(),
        before: "old".into(),
        after: "new".into(),
        expires,
        seconds: 60,
    };
    assert!(svc.change_string(&id, edit(), "wrong").await.is_err());
    svc.change_string(&id, edit(), &pass).await.unwrap();
    let item = svc.list_copies().unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    svc.recover(&item, true).await.unwrap();
    assert_eq!(
        redis::cmd("GET")
            .arg(&skey)
            .query_async::<String>(&mut conn)
            .await
            .unwrap(),
        "old"
    );
    let value = vec![0u8, 1, 255, 200];
    redis::cmd("SET")
        .arg(&key)
        .arg(&value)
        .arg("PX")
        .arg(60000)
        .arg("NX")
        .query_async::<String>(&mut conn)
        .await
        .unwrap();
    assert!(svc.guarded_delete(&id, &key, "").await.is_err());
    assert!(svc.guarded_delete(&id, &key, "incorrect").await.is_err());
    assert_eq!(
        redis::cmd("GET")
            .arg(&key)
            .query_async::<Vec<u8>>(&mut conn)
            .await
            .unwrap(),
        value
    );
    svc.guarded_delete(&id, &key, &pass).await.unwrap();
    assert!(!redis::cmd("EXISTS")
        .arg(&key)
        .query_async::<bool>(&mut conn)
        .await
        .unwrap());
    let rows = svc.list_copies().unwrap();
    assert_eq!(rows[0]["label"], key);
    assert_eq!(rows[0]["pending"], false);
    let item = rows[0]["id"].as_str().unwrap();
    redis::cmd("SET")
        .arg(&key)
        .arg("new")
        .arg("PX")
        .arg(1000)
        .arg("NX")
        .query_async::<String>(&mut conn)
        .await
        .unwrap();
    assert!(svc.recover(item, true).await.is_err());
    assert_eq!(
        redis::cmd("GET")
            .arg(&key)
            .query_async::<String>(&mut conn)
            .await
            .unwrap(),
        "new"
    );
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    svc.recover(item, true).await.unwrap();
    assert_eq!(
        redis::cmd("GET")
            .arg(&key)
            .query_async::<Vec<u8>>(&mut conn)
            .await
            .unwrap(),
        value
    );
    assert!((1..=60000).contains(
        &redis::cmd("PTTL")
            .arg(&key)
            .query_async::<i64>(&mut conn)
            .await
            .unwrap()
    ));
    assert!(svc.list_copies().unwrap().is_empty());
    svc.guarded_delete(&id, &key, &pass).await.unwrap();
    // 先清理第二次删除的快照，再逐一验证复合数据类型。
    svc.recover(svc.list_copies().unwrap()[0]["id"].as_str().unwrap(), false)
        .await
        .unwrap();
    for (cmd, args) in [
        ("HSET", vec!["f", "1"]),
        ("LPUSH", vec!["a", "b"]),
        ("SADD", vec!["x", "y"]),
        ("ZADD", vec!["3", "m"]),
    ] {
        let name = format!("datahub:test:{}", uuid::Uuid::new_v4());
        redis::pipe()
            .atomic()
            .cmd(cmd)
            .arg(&name)
            .arg(&args)
            .ignore()
            .cmd("PEXPIRE")
            .arg(&name)
            .arg(60000)
            .ignore()
            .query_async::<()>(&mut conn)
            .await
            .unwrap();
        let before = redis::cmd("DUMP")
            .arg(&name)
            .query_async::<Vec<u8>>(&mut conn)
            .await
            .unwrap();
        svc.guarded_delete(&id, &name, &pass).await.unwrap();
        svc.recover(svc.list_copies().unwrap()[0]["id"].as_str().unwrap(), true)
            .await
            .unwrap();
        let after = redis::cmd("DUMP")
            .arg(&name)
            .query_async::<Vec<u8>>(&mut conn)
            .await
            .unwrap();
        assert_eq!(before, after);
    }
    redis::cmd("SET")
        .arg(&key)
        .arg(vec![42u8; 1048577])
        .arg("PX")
        .arg(3000)
        .arg("NX")
        .query_async::<String>(&mut conn)
        .await
        .unwrap();
    assert!(svc.guarded_delete(&id, &key, &pass).await.is_err());
    assert_eq!(
        redis::cmd("STRLEN")
            .arg(&key)
            .query_async::<usize>(&mut conn)
            .await
            .unwrap(),
        1048577
    );
    assert!(svc.list_copies().unwrap().is_empty());
    let key = format!("datahub:test:{}", uuid::Uuid::new_v4());
    redis::cmd("SET")
        .arg(&key)
        .arg(&value)
        .arg("PX")
        .arg(60000)
        .arg("NX")
        .query_async::<String>(&mut conn)
        .await
        .unwrap();
    svc.guarded_delete(&id, &key, &pass).await.unwrap();
    svc.sessions.lock().unwrap().clear();
    svc.recover(svc.list_copies().unwrap()[0]["id"].as_str().unwrap(), false)
        .await
        .unwrap();
    assert!(svc.list_copies().unwrap().is_empty());
    std::fs::remove_file(svc.db.0).unwrap();
}

#[tokio::test]
#[ignore = "仅对 dev-transfer-mysql 和 dev-transfer-pg 的随机测试表执行"]
async fn transfer_cycle() {
    let svc = service();
    svc.db.init_bin().unwrap();
    svc.bin.vault.init_key(&[73; 32]).unwrap();
    svc.db.init().unwrap();
    let run = env::var("DATAHUB_RUN_ID").unwrap();
    assert!(run.chars().all(|c| c.is_ascii_alphanumeric()) && run.len() == 11);
    let register = |kind, port, key| {
        let mut p = profile(kind, port);
        p.env = if kind == "mysql" { "local" } else { "prod" }.into();
        p.database = "transfer_lab".into();
        p.username = "transfer_lab".into();
        let id = svc.db.insert(&p, None).unwrap();
        let pass = env::var(key).unwrap();
        assert!(!pass.is_empty());
        svc.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), pass.clone());
        (id, pass, p)
    };
    let mysql = register("mysql", 23306, "DATAHUB_TRANSFER_MYSQL");
    let pg = register("postgres", 25432, "DATAHUB_TRANSFER_PG");
    for (src, dst, from, prefix) in [
        (&mysql, &pg, "dh_src_", "public."),
        (&pg, &mysql, "public.dh_dst_", ""),
    ] {
        let request = |name: &str| transfer::Request {
            source: src.0.clone(),
            mapping: Default::default(),
            destination: dst.0.clone(),
            source_table: format!("{from}{run}"),
            destination_table: format!("{prefix}{name}{run}"),
        };
        let preview = svc.preview(request("dh_dst_")).await.unwrap();
        assert_eq!(preview["count"], 601);
        assert!(preview.get("rows").is_none());
        let token = preview["token"].as_str().unwrap();
        assert!(svc.apply(token, "wrong").await.is_err());
        assert_eq!(svc.apply(token, &dst.1).await.unwrap()["written"], 601);
        assert!(svc.apply(token, &dst.1).await.is_err());
        assert_eq!(svc.reconcile(token).await.unwrap()["matched"], 601);
        let read = async |sql: String| svc.run(&dst.2, &dst.1, "query", &sql).await.unwrap();
        let check = read(format!(
            "SELECT COUNT(*), COUNT(label), MAX(price) FROM dh_dst_{run}"
        ))
        .await;
        assert_eq!(check["rows"][0], json!(["601", "600", "601.25"]));
        let value = read(format!("SELECT label FROM dh_dst_{run} WHERE id=2")).await;
        assert_eq!(value["rows"][0][0], "传输测试-2");
        let conflict = svc.preview(request("dh_conflict_")).await.unwrap();
        let error = svc
            .apply(conflict["token"].as_str().unwrap(), &dst.1)
            .await
            .unwrap_err();
        assert!(error.contains("回滚"), "{error}");
        let remaining = read(format!(
            "SELECT COUNT(*), MAX(label) FROM dh_conflict_{run}"
        ))
        .await;
        assert_eq!(remaining["rows"][0], json!(["1", "保留原值"]));
    }
    std::fs::remove_file(svc.db.0).unwrap();
}

#[tokio::test]
#[ignore = "依赖两台隔离测试库中的随机表"]
async fn editor_cycle() {
    let svc = service();
    svc.db.init().unwrap();
    svc.db.init_bin().unwrap();
    svc.bin.vault.init_key(&[41; 32]).unwrap();
    let run = env::var("DATAHUB_RUN_ID").unwrap();
    assert!(run.chars().all(|c| c.is_ascii_alphanumeric()) && run.len() == 11);
    for (kind, port, var) in [
        ("mysql", 23306, "DATAHUB_TRANSFER_MYSQL"),
        ("postgres", 25432, "DATAHUB_TRANSFER_PG"),
    ] {
        let mut p = profile(kind, port);
        p.env = "prod".into();
        p.database = "transfer_lab".into();
        p.username = "transfer_lab".into();
        let id = svc.db.insert(&p, None).unwrap();
        let pass = env::var(var).unwrap();
        svc.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), pass.clone());
        let obj = |table: &str| {
            if kind == "mysql" {
                format!("`{table}`")
            } else {
                format!("\"public\".\"{table}\"")
            }
        };
        let table = format!("dh_edit_{run}");
        let read = async |sql: String| svc.run(&p, &pass, "query", &sql).await.unwrap();
        let query = || format!("SELECT * FROM {} LIMIT 100;", obj(&table));
        let object = if kind == "mysql" {
            table.clone()
        } else {
            format!("public.{table}")
        };
        let schema = svc
            .execute(&id, "schema", "describe", &object)
            .await
            .unwrap();
        assert_eq!(schema["object"], object);
        assert_eq!(schema["design"], true);
        assert_eq!(schema["rows"], json!([]));
        assert!(schema.get("versions").is_none());
        assert!(svc
            .run(&p, &pass, "describe", "bad;SELECT 1")
            .await
            .is_err());
        let before = read(query()).await;
        assert_eq!(schema["fields"], before["fields"]);
        eprintln!(
            "{kind} headers={}, design={}",
            before["comments"], before["design"]
        );
        assert_eq!(before["comments"][2], "商品名称");
        assert_eq!(before["design"], true);
        assert_eq!(before["fields"][4]["editable"], false);
        assert!(read(format!(
            "SELECT * FROM {} LIMIT 100;",
            obj(&format!("dh_nokey_{run}"))
        ))
        .await
        .get("versions")
        .is_none());
        let aliased = read(format!("SELECT label AS item, 2+3 AS item FROM {table}")).await;
        assert_eq!(aliased["comments"], json!(["商品名称", ""]));
        assert!(aliased.get("versions").is_none());
        let index = before["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r[0] == "1")
            .unwrap();
        let change = |kind: &str, column: &str, value: &str| edit::Change {
            design: None,
            records: vec![],
            cells: vec![],
            edits: vec![],
            kind: kind.into(),
            table: before["object"].as_str().unwrap().into(),
            column: column.into(),
            value: Some(value.into()),
            keys: [("tenant".into(), "1".into()), ("id".into(), "1".into())].into(),
            version: before["versions"][index].as_str().unwrap().into(),
        };
        let preview = async |c: edit::Change| {
            svc.edit_preview(&id, c).await.unwrap()["token"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let latest = || {
            svc.list_copies().unwrap()[0]["id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert!(svc
            .edit_preview(&id, change("cell", "id", "3"))
            .await
            .is_err());
        assert!(svc
            .edit_preview(&id, change("cell", "password", "3"))
            .await
            .is_err());
        assert!(svc
            .edit_preview(&id, change("add", "bad;name", "INTEGER"))
            .await
            .is_err());
        let token = preview(change("cell", "label", "新值'中文")).await;
        assert!(svc.edit_apply(&token, "invalid").await.is_err());
        assert!(svc.list_copies().unwrap().is_empty());
        svc.edit_apply(&token, &pass).await.unwrap();
        assert!(svc.edit_apply(&token, &pass).await.is_err());
        let actual = read(format!("SELECT label FROM {table} ORDER BY tenant")).await;
        assert_eq!(actual["rows"], json!([["新值'中文"], [null]]));
        assert!(svc
            .edit_preview(&id, change("cell", "label", "并发"))
            .await
            .is_err());
        svc.recover(&latest(), true).await.unwrap();
        assert_eq!(
            read(format!("SELECT label FROM {table} WHERE tenant=1")).await["rows"][0][0],
            "测试"
        );
        let mut clear = change("cell", "label", "");
        clear.value = None;
        let token = preview(clear).await;
        svc.edit_apply(&token, &pass).await.unwrap();
        assert_eq!(
            read(format!("SELECT label FROM {table} WHERE tenant=1")).await["rows"][0][0],
            Value::Null
        );
        let first_copy = latest();
        let current = read(query()).await;
        let index = current["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r[0] == "1")
            .unwrap();
        let mut second = change("cell", "price", "4.56");
        second.version = current["versions"][index].as_str().unwrap().into();
        let token = preview(second).await;
        svc.edit_apply(&token, &pass).await.unwrap();
        assert!(svc.recover(&first_copy, true).await.is_err());
        let second_copy = svc
            .list_copies()
            .unwrap()
            .into_iter()
            .find(|item| item["id"] != first_copy)
            .unwrap();
        svc.recover(second_copy["id"].as_str().unwrap(), true)
            .await
            .unwrap();
        svc.recover(&first_copy, true).await.unwrap();
        assert_eq!(
            read(format!("SELECT label FROM {table} WHERE tenant=1")).await["rows"][0][0],
            "测试"
        );
        let token = preview(change("rename", "label", "label_v2")).await;
        svc.edit_apply(&token, &pass).await.unwrap();
        assert_eq!(read(query()).await["columns"][2], "label_v2");
        svc.recover(&latest(), true).await.unwrap();
        if kind == "postgres" {
            let token = preview(change("comment", "label", "客户的'名称")).await;
            svc.edit_apply(&token, &pass).await.unwrap();
            assert_eq!(read(query()).await["comments"][2], "客户的'名称");
            svc.recover(&latest(), true).await.unwrap();
        }
        assert_eq!(read(query()).await["comments"][2], "商品名称");
        let token = preview(change("add", "notes", "TEXT")).await;
        svc.edit_apply(&token, &pass).await.unwrap();
        assert_eq!(read(query()).await["columns"][5], "notes");
        assert!(svc.recover(&latest(), true).await.is_err());
        svc.recover(&latest(), false).await.unwrap();
    }
    std::fs::remove_file(svc.db.0).unwrap();
}

#[tokio::test]
#[ignore = "需要已授权的本机 KingbaseES V8 测试实例"]
async fn verify_kingbase() {
    let svc = service();
    let mut p = profile("kingbase", 54321);
    p.host = "localhost".into();
    p.username = env::var("DATAHUB_TEST_KINGBASE_USER").unwrap();
    p.database = env::var("DATAHUB_TEST_KINGBASE_DB").unwrap();
    let pass = env::var("DATAHUB_TEST_KINGBASE").unwrap();
    p.validate().unwrap();
    let version = svc.run(&p, &pass, "test", "").await.unwrap();
    assert!(version["version"].is_string());
    let catalog = svc.run(&p, &pass, "catalog", "").await.unwrap();
    assert!(catalog["objects"].is_array());
    let result = svc.run(&p, &pass, "query", "SELECT 42 AS n").await.unwrap();
    assert_eq!(result["rows"][0][0], "42");
}

#[test]
fn edit_keeps_identity_and_isolates_secrets() {
    let svc = service();
    svc.db.init().unwrap();
    svc.db.init_bin().unwrap();
    let mut p = profile("mysql", 23306);
    let id = svc.db.insert(&p, None).unwrap();
    svc.sessions
        .lock()
        .unwrap()
        .insert(id.clone(), "fixture".into());
    p.name = "修改备注".into();
    p.env = "local".into();
    assert_eq!(svc.edit_secret(&id, &p, "").unwrap(), "fixture");
    svc.db.update(&id, &p, None).unwrap();
    assert_eq!(svc.db.get(&id).unwrap().0.name, "修改备注");
    assert_eq!(svc.db.list().unwrap().len(), 1);
    p.driver_id = "a".repeat(64);
    assert!(svc.edit_secret(&id, &p, "").is_err());
    p.driver_id.clear();
    p.host = "localhost".into();
    assert!(svc.edit_secret(&id, &p, "").is_err());
    assert_eq!(svc.edit_secret(&id, &p, "new").unwrap(), "new");
    svc.db.stage("backup", &id, b"fixture").unwrap();
    assert!(svc.edit_secret(&id, &p, "new").is_err());
    p.driver_id = "../../bad".into();
    assert!(p.validate().is_err());
    std::fs::remove_file(svc.db.0).unwrap();
}

#[tokio::test]
#[ignore = "使用包内 JDBC 和独立临时驱动目录"]
async fn driver_cycle() {
    let mut svc = service();
    let temp = env::temp_dir().join(format!("dh-driver-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&temp).unwrap();
    svc.db.0 = temp.join("workspace.sqlite");
    svc.db.init().unwrap();
    let mut p = profile("postgres", 25432);
    let path = svc.resolve_driver(&p).unwrap().file;
    let list = svc.list_drivers("postgres").await.unwrap();
    assert_eq!(list["items"][0]["driverClass"], "org.postgresql.Driver");
    assert_eq!(list["items"][0]["id"], "");
    let bad = temp.join("broken.jar");
    std::fs::write(&bad, b"not a jar").unwrap();
    assert!(svc.inspect_driver("postgres", bad.clone()).await.is_err());
    assert!(svc.inspect_driver("redis", path.clone()).await.is_err());
    let inspect = async |kind: &str, file: std::path::PathBuf| {
        svc.inspect_driver(kind, file).await.unwrap()["token"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let token = inspect("mysql", path.clone()).await;
    assert!(svc.import_driver(&token).await.is_err());
    std::fs::copy(&path, &bad).unwrap();
    let token = inspect("postgres", bad.clone()).await;
    std::fs::write(&bad, b"changed").unwrap();
    assert!(svc.import_driver(&token).await.is_err());
    let token = inspect("postgres", path.clone()).await;
    assert!(
        svc.list_drivers("postgres").await.unwrap()["items"]
            .as_array()
            .unwrap()
            .len()
            == 1
    );
    let id = svc.import_driver(&token).await.unwrap();
    assert!(svc.import_driver(&token).await.is_err());
    assert!(svc.inspect_driver("postgres", path.clone()).await.is_err());
    assert_eq!(
        svc.list_drivers("postgres").await.unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    svc.change_driver("postgres", &id, false).unwrap();
    assert_eq!(svc.list_drivers("postgres").await.unwrap()["defaultId"], id);
    assert!(svc.change_driver("postgres", &id, true).is_err());
    assert_eq!(svc.resolve_driver(&p).unwrap().file, path);
    p.driver_id = id.clone();
    let copied = svc.resolve_driver(&p).unwrap().file;
    assert!(copied.starts_with(&temp));
    let conn = svc.db.insert(&p, None).unwrap();
    assert_eq!(svc.db.get(&conn).unwrap().0.driver_id, id);
    assert_eq!(
        svc.run(&p, "", "driver", "").await.unwrap_err(),
        "请求无效或文本超出上限"
    );
    svc.change_driver("postgres", "", false).unwrap();
    assert!(svc.change_driver("postgres", &id, true).is_err());
    svc.db.remove(&conn).unwrap();
    std::fs::write(&copied, b"tampered").unwrap();
    assert!(svc.resolve_driver(&p).is_err());
    svc.change_driver("postgres", &id, true).unwrap();
    assert!(!copied.exists() && path.exists());
    assert!(svc.resolve_driver(&p).is_err());
    std::fs::remove_dir_all(temp).unwrap();
}

#[tokio::test]
#[ignore = "仅使用 dev-transfer-pg、dev-transfer-mysql 和独立临时驱动目录"]
async fn custom_driver_connection() {
    for (kind, port, key) in [
        ("postgres", 25432, "DATAHUB_TRANSFER_PG"),
        ("mysql", 23306, "DATAHUB_TRANSFER_MYSQL"),
    ] {
        let mut svc = service();
        let temp = env::temp_dir().join(format!("dh-connection-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&temp).unwrap();
        svc.db.0 = temp.join("workspace.sqlite");
        svc.db.init().unwrap();
        svc.db.init_bin().unwrap();
        let mut p = profile(kind, port);
        p.database = "transfer_lab".into();
        p.username = "transfer_lab".into();
        let password = env::var(key).unwrap();
        assert!(!password.is_empty());
        let id = svc.db.insert(&p, None).unwrap();
        svc.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), password.clone());
        let path = svc.resolve_driver(&p).unwrap().file;
        let candidate = svc.inspect_driver(kind, path).await.unwrap();
        let driver = svc
            .import_driver(candidate["token"].as_str().unwrap())
            .await
            .unwrap();
        svc.change_driver(kind, &driver, false).unwrap();
        p.env = "prod".into();
        p.name = "测试用分析库".into();
        svc.update_connection(&id, &p, "", false).await.unwrap();
        let old = svc.db.get(&id).unwrap().0;
        assert!(old.driver_id.is_empty() && old.name == p.name);
        p.driver_id = driver;
        assert!(svc.update_connection(&id, &p, "", false).await.is_err());
        assert!(svc
            .update_connection(&id, &p, "invalid", false)
            .await
            .is_err());
        assert!(svc.db.get(&id).unwrap().0.driver_id.is_empty());
        svc.update_connection(&id, &p, &password, false)
            .await
            .unwrap();
        assert_eq!(svc.db.get(&id).unwrap().0.driver_id, p.driver_id);
        assert_eq!(svc.db.list().unwrap().len(), 1);
        let result = svc
            .execute(&id, "fixture", "query", "SELECT 42 AS n")
            .await
            .unwrap();
        assert_eq!(result["rows"][0][0], "42");
        std::fs::remove_dir_all(temp).unwrap();
    }
}

#[tokio::test]
#[ignore = "仅使用 dev-transfer-mysql 和 dev-transfer-pg 隔离表验证结构批量编辑"]
async fn schema_cycle() {
    let svc = service();
    svc.db.init().unwrap();
    svc.db.init_bin().unwrap();
    svc.bin.vault.init_key(&[56; 32]).unwrap();
    let run = env::var("DATAHUB_RUN_ID").unwrap();
    assert!(run.len() == 11 && run.chars().all(|c| c.is_ascii_alphanumeric()));
    for (kind, port, var) in [
        ("mysql", 23306, "DATAHUB_TRANSFER_MYSQL"),
        ("postgres", 25432, "DATAHUB_TRANSFER_PG"),
    ] {
        let mut p = profile(kind, port);
        p.database = "transfer_lab".into();
        p.username = "transfer_lab".into();
        let id = svc.db.insert(&p, None).unwrap();
        let pass = env::var(var).unwrap();
        svc.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), pass.clone());
        let table = format!(
            "{}dh_edit_{run}",
            if kind == "mysql" { "" } else { "public." }
        );
        let describe = async || svc.run(&p, &pass, "describe", &table).await.unwrap();
        let old = describe().await;
        let rowset = async || {
            svc.run(
                &p,
                &pass,
                "browse",
                &json!({"object":table,"size":50,"page":1}).to_string(),
            )
            .await
            .unwrap()
        };
        let initial = rowset().await;
        let cell = |i: usize, col: &str, v: &str| json!({"column":col,"keys":{"tenant":initial["rows"][i][0],"id":initial["rows"][i][1]},"value":v,"version":initial["versions"][i]});
        let make_batch = |cells: Value| -> edit::Change {
            serde_json::from_value(
                json!({"kind":"batch","table":table,"column":"多行","cells":cells}),
            )
            .unwrap()
        };
        let first = cell(0, "label", "修改后");
        let next = cell(0, "price", "2.68");
        let second = cell(1, "label", "另一行");
        let bad = cell(1, "price", "bad");
        let plan = svc
            .edit_preview(&id, make_batch(json!([first, bad])))
            .await
            .unwrap();
        assert!(svc
            .edit_apply(plan["token"].as_str().unwrap(), &pass)
            .await
            .is_err());
        assert_eq!(rowset().await["rows"], initial["rows"]);
        let plan = svc
            .edit_preview(&id, make_batch(json!([first, next, second])))
            .await
            .unwrap();
        svc.edit_apply(plan["token"].as_str().unwrap(), &pass)
            .await
            .unwrap();
        let changed = rowset().await;
        assert_eq!(changed["rows"][0][2], "修改后");
        assert_eq!(changed["rows"][0][3], "2.68");
        assert_eq!(changed["rows"][1][2], "另一行");
        let copies = svc.list_copies().unwrap();
        let batch = copies
            .iter()
            .find(|c| c["kind"] == "batch" && c["pending"] == false)
            .unwrap();
        svc.recover(batch["id"].as_str().unwrap(), true)
            .await
            .unwrap();
        assert_eq!(rowset().await["rows"], initial["rows"]);
        let name = json!({"original":"label","name":"item_name","type":"VARCHAR","length":150,"scale":null,"nullable":true,"defaultMode":"constant","defaultValue":"","comment":"商品's \\备注"});
        let price = json!({"original":"price","name":"price","type":"DECIMAL","length":14,"scale":3,"nullable":false,"defaultMode":"constant","defaultValue":"12.30","comment":"价格"});
        let count = json!({"original":"","name":"count_col","type":"INTEGER","nullable":true,"defaultMode":"null","defaultValue":"","comment":"数量"});
        let change = |items: Value| -> edit::Change {
            serde_json::from_value(json!({"table":table,"kind":"schema","column":"批量修改","edits":items,"version":old["schemaVersion"]})).unwrap()
        };
        for (attr, v) in [
            ("nullable", json!(false)),
            ("length", json!(1)),
            ("type", json!("TEXT;DROP")),
            ("defaultMode", json!("function")),
        ] {
            let mut bad = name.clone();
            bad[attr] = v;
            assert!(svc.edit_preview(&id, change(json!([bad]))).await.is_err());
        }
        let mut add = count.clone();
        if kind == "mysql" {
            add["type"] = json!("INT");
        }
        let plan = svc
            .edit_preview(&id, change(json!([name, price, add])))
            .await
            .unwrap();
        assert!(plan["sql"].as_str().unwrap().contains("item_name"));
        assert!(plan["sql"].as_str().unwrap().contains("DEFAULT NULL"));
        let token = plan["token"].as_str().unwrap();
        assert!(svc.edit_apply(token, "invalid").await.is_err());
        svc.edit_apply(token, &pass).await.unwrap();
        let after = describe().await;
        assert_eq!(after["definitions"][2]["name"], "item_name");
        assert_eq!(after["definitions"][2]["defaultMode"], "constant");
        assert_eq!(after["definitions"][2]["defaultValue"], "");
        assert_eq!(after["definitions"][3]["nullable"], false);
        assert!(svc.edit_preview(&id, change(json!([price]))).await.is_err());
        let item = svc.list_copies().unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        svc.recover(&item, true).await.unwrap();
        let back = describe().await;
        assert_eq!(back["definitions"][2], old["definitions"][2]);
        assert_eq!(back["definitions"][3], old["definitions"][3]);
        assert_eq!(back["definitions"][5]["name"], "count_col");
        let wider = json!({"original":"count_col","name":"count_col","type":"BIGINT","nullable":true,"defaultMode":"constant","defaultValue":"42","comment":"件数"});
        let stamp = json!({"original":"","name":"created_stamp","type":"TIMESTAMP","nullable":true,"defaultMode":"now","defaultValue":"CURRENT_TIMESTAMP","comment":"创建时间"});
        let text = json!({"original":"label","name":"label","type":"TEXT","nullable":true,"defaultMode":"none","defaultValue":"","comment":"名称"});
        let mut second = change(json!([wider, stamp, text]));
        second.version = back["schemaVersion"].as_str().unwrap().to_owned();
        let plan = svc.edit_preview(&id, second).await.unwrap();
        svc.edit_apply(plan["token"].as_str().unwrap(), &pass)
            .await
            .unwrap();
        let updated = describe().await;
        assert_eq!(updated["definitions"][2]["type"], "TEXT");
        assert_eq!(updated["definitions"][5]["type"], "BIGINT");
        assert_eq!(updated["definitions"][5]["defaultValue"], "42");
        assert_eq!(updated["definitions"][6]["defaultMode"], "now");
        let item = svc.list_copies().unwrap()[0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        svc.recover(&item, true).await.unwrap();
        let restored = describe().await;
        assert_eq!(restored["definitions"][2], back["definitions"][2]);
        assert_eq!(restored["definitions"][5], back["definitions"][5]);
        assert_eq!(restored["definitions"][6], updated["definitions"][6]);
    }
    std::fs::remove_file(svc.db.0).unwrap();
}

#[tokio::test]
#[ignore = "仅在 dev-transfer 两台隔离库中测试新增、回滚和版本校验"]
async fn records_cycle() {
    let svc = service();
    svc.db.init().unwrap();
    svc.db.init_bin().unwrap();
    svc.bin.vault.init_key(&[89; 32]).unwrap();
    let run = env::var("DATAHUB_RUN_ID").unwrap();
    assert!(run.len() == 11 && run.chars().all(|c| c.is_ascii_alphanumeric()));
    for (kind, port, var) in [
        ("mysql", 23306, "DATAHUB_TRANSFER_MYSQL"),
        ("postgres", 25432, "DATAHUB_TRANSFER_PG"),
    ] {
        let mut p = profile(kind, port);
        p.database = "transfer_lab".into();
        p.username = p.database.clone();
        let pass = env::var(var).unwrap();
        let id = svc.db.insert(&p, None).unwrap();
        svc.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), pass.clone());
        let obj = |prefix: &str| {
            format!(
                "{}dh_{prefix}_{run}",
                if kind == "mysql" { "" } else { "public." }
            )
        };
        let table = obj("new");
        let read = async || {
            svc.run(
                &p,
                &pass,
                "browse",
                &json!({"object":obj("new"),"page":1,"size":100}).to_string(),
            )
            .await
            .unwrap()
        };
        let add = |table: &str, values: Value| -> edit::Change {
            serde_json::from_value(json!({"kind":"insert","table":table,"column":"","records":values.as_array().unwrap().iter().map(|v|json!({"values":v})).collect::<Vec<_>>()})).unwrap()
        };
        let data = json!([{"label":"甲","price":"1.2"},{"label":"乙","note":null},{"label":"丙","note":""}]);
        let plan = svc.edit_preview(&id, add(&table, data)).await.unwrap();
        assert!(read().await["rows"].as_array().unwrap().is_empty());
        let token = plan["token"].as_str().unwrap();
        assert!(svc.edit_apply(token, "wrong").await.is_err());
        svc.edit_apply(token, &pass).await.unwrap();
        assert!(svc.edit_apply(token, &pass).await.is_err());
        let result = read().await;
        let r = &result["rows"];
        assert_eq!(r.as_array().unwrap().len(), 3);
        assert_eq!(r[0][2], "默认");
        assert!(r[1][2].is_null());
        assert_eq!(r[2][2], "");
        let conflict = svc
            .edit_preview(
                &id,
                add(&table, json!([{"label":"不能残留"},{"label":"甲"}])),
            )
            .await
            .unwrap();
        assert!(svc
            .edit_apply(conflict["token"].as_str().unwrap(), &pass)
            .await
            .is_err());
        assert_eq!(&read().await["rows"], r);
        let t = obj("edit");
        assert!(svc
            .edit_preview(
                &id,
                add(&t, json!([{"tenant":"1","id":"1","label":"重复"}]))
            )
            .await
            .is_err());
        assert!(svc
            .edit_preview(
                &id,
                add(&t, json!([{"tenant":"1","id":"7","password":"x"}]))
            )
            .await
            .is_err());
        let explicit = svc
            .edit_preview(
                &id,
                add(
                    &t,
                    json!([{"tenant":"1","id":"7","label":"复制","price":"5.00"}]),
                ),
            )
            .await
            .unwrap();
        svc.edit_apply(explicit["token"].as_str().unwrap(), &pass)
            .await
            .unwrap();
        let items = svc.list_copies().unwrap();
        let item = items.iter().find(|v| v["kind"] == "insert").unwrap()["id"]
            .as_str()
            .unwrap();
        assert!(svc.recover(item, true).await.is_err());
        assert_eq!(&read().await["rows"], r);
        let remove = |name: &str, records: Value| -> edit::Change {
            serde_json::from_value(
                json!({"kind":"deleteRows","table":name,"column":"","records":records}),
            )
            .unwrap()
        };
        let parent = svc
            .run(
                &p,
                &pass,
                "browse",
                &json!({"object":obj("parent"),"page":1,"size":100}).to_string(),
            )
            .await
            .unwrap();
        let cascade = remove(
            &obj("parent"),
            json!([{"values":{"id":"1"},"version":parent["versions"][0]}]),
        );
        assert!(svc
            .edit_preview(&id, cascade)
            .await
            .unwrap_err()
            .contains("级联"));
        assert!(svc.edit_preview(&id, remove(&table,
            json!([{"values":{"id":r[0][0]},"version":result["versions"][0]}, {"values":{"id":r[1][0]},"version":"0".repeat(64)}])
        )).await.is_err());
        assert_eq!(&read().await["rows"], r);
        let remove_pair = || {
            remove(
                &table,
                json!([{"values":{"id":r[0][0]},"version":result["versions"][0]},{"values":{"id":r[1][0]},"version":result["versions"][1]}]),
            )
        };
        let del = svc.edit_preview(&id, remove_pair()).await.unwrap();
        assert!(del.get("old").is_none());
        let token = del["token"].as_str().unwrap();
        assert!(svc.edit_apply(token, "wrong").await.is_err());
        assert_eq!(&read().await["rows"], r);
        svc.edit_apply(token, &pass).await.unwrap();
        assert_eq!(read().await["rows"], json!([r[2]]));
        let find_copy = || {
            svc.list_copies()
                .unwrap()
                .into_iter()
                .find(|v| v["owner"] == id && v["kind"] == "deleteRows")
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let deleted = find_copy();
        svc.recover(&deleted, true).await.unwrap();
        assert_eq!(&read().await["rows"], r);
        assert!(svc.recover(&deleted, true).await.is_err());
        let read_pair = async || {
            svc.run(
                &p,
                &pass,
                "browse",
                &json!({"object":obj("edit"),"page":1,"size":100}).to_string(),
            )
            .await
            .unwrap()
        };
        let before = read_pair().await;
        let pair = remove(
            &t,
            json!([{"values":{"tenant":"1","id":"1"},"version":before["versions"][0]},{"values":{"tenant":"1","id":"7"},"version":before["versions"][1]}]),
        );
        let del = svc.edit_preview(&id, pair).await.unwrap();
        svc.edit_apply(del["token"].as_str().unwrap(), &pass)
            .await
            .unwrap();
        let new = svc
            .edit_preview(
                &id,
                add(&t, json!([{"tenant":"1","id":"7","label":"占用原主键"}])),
            )
            .await
            .unwrap();
        svc.edit_apply(new["token"].as_str().unwrap(), &pass)
            .await
            .unwrap();
        let deleted = find_copy();
        let now = read_pair().await;
        assert!(svc.recover(&deleted, true).await.is_err());
        assert_eq!(find_copy(), deleted);
        assert_eq!(read_pair().await["rows"], now["rows"]);
    }
    std::fs::remove_file(svc.db.0).unwrap();
}

#[tokio::test]
#[ignore = "仅在两个 dev-transfer 隔离实例上验证新建表及约束"]
async fn design_cycle() {
    let svc = service();
    svc.db.init().unwrap();
    svc.db.init_bin().unwrap();
    svc.bin.vault.init_key(&[97; 32]).unwrap();
    let run = env::var("DATAHUB_RUN_ID").unwrap();
    assert!(run.len() == 11 && run.chars().all(|c| c.is_ascii_alphanumeric()));
    for (kind, port, var) in [
        ("mysql", 23306, "DATAHUB_TRANSFER_MYSQL"),
        ("postgres", 25432, "DATAHUB_TRANSFER_PG"),
    ] {
        let mut p = profile(kind, port);
        p.database = "transfer_lab".into();
        p.username = p.database.clone();
        let pass = env::var(var).unwrap();
        let id = svc.db.insert(&p, None).unwrap();
        svc.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), pass.clone());
        let obj = |prefix: &str| {
            format!(
                "{}dh_{prefix}_{run}",
                if kind == "mysql" { "" } else { "public." }
            )
        };
        let table = obj("designed");
        let change = |name: &str, spec: Value| -> edit::Change {
            serde_json::from_value(
                json!({"kind":"design","table":table,"column":name,"design":spec}),
            )
            .unwrap()
        };
        let preview = async |name: &str, spec: Value| {
            let plan = svc
                .edit_preview(&id, change(name, spec))
                .await
                .unwrap_or_else(|e| panic!("{kind} {name} 预检 {e}"));
            assert!(plan["sql"].as_str().is_some_and(|s| !s.is_empty()));
            assert!(plan.get("definition").is_none());
            plan["token"].as_str().unwrap().to_string()
        };
        let commit = async |name: &str, spec: Value| {
            let token = preview(name, spec).await;
            svc.edit_apply(&token, &pass)
                .await
                .unwrap_or_else(|e| panic!("{kind} {name} 提交 {e}"));
            assert!(svc.edit_apply(&token, &pass).await.is_err());
        };
        let int = if kind == "mysql" { "INT" } else { "INTEGER" };
        let field = |name: &str, primary: bool| json!({"name":name,"type":int,"primary":primary,"generated":false,"nullable":false,"defaultMode":"none","defaultValue":"","comment":""});
        let create = json!({"operation":"create","fields":[
            {"name":"row_id","type":"BIGINT","primary":true,"generated":true,"nullable":false,"defaultMode":"none","defaultValue":"","comment":"主键"},
            field("tenant",false),field("id",false),
            {"name":"title","type":"VARCHAR","length":80,"primary":false,"generated":false,"nullable":true,"defaultMode":"constant","defaultValue":"a'b","comment":"名称"},
            {"name":"cost","type":"DECIMAL","length":10,"scale":2,"primary":false,"generated":false,"nullable":false,"defaultMode":"constant","defaultValue":"0.00","comment":""}
        ]});
        let mut invalid = create.clone();
        invalid["fields"][0]["type"] = json!("BIGINT; SELECT 1");
        assert!(svc.edit_preview(&id, change("", invalid)).await.is_err());
        let token = preview("", create.clone()).await;
        assert!(svc.edit_apply(&token, "wrong").await.is_err());
        svc.edit_apply(&token, &pass)
            .await
            .unwrap_or_else(|e| panic!("{kind} 建表 {e}"));
        assert!(svc.edit_preview(&id, change("", create)).await.is_err());
        let item = svc
            .list_copies()
            .unwrap()
            .into_iter()
            .find(|e| e["owner"] == id && e["kind"] == "design")
            .unwrap();
        assert!(svc
            .recover(item["id"].as_str().unwrap(), true)
            .await
            .is_err());
        let idx = json!({"operation":"index","columns":["tenant","id"]});
        let index = format!("idx_{run}");
        // 模拟另一窗口在预览与提交之间增加索引，旧预览必须失效。
        let stale = preview(
            &format!("old_{run}"),
            json!({"operation":"index","columns":["cost"]}),
        )
        .await;
        let previous = svc.bin.edit.lock().unwrap().take();
        commit(&index, idx.clone()).await;
        *svc.bin.edit.lock().unwrap() = previous;
        assert!(svc
            .edit_apply(&stale, &pass)
            .await
            .unwrap_err()
            .contains("字段定义已变化"));
        assert!(svc.edit_preview(&id, change(&index, idx)).await.is_err());
        commit(
            &format!("uq_{run}"),
            json!({"operation":"unique","columns":["title","tenant"]}),
        )
        .await;
        let mut fk = json!({"operation":"foreign","columns":["tenant","id"],"reference":obj("edit"),"targets":["id","tenant"]});
        let foreign = format!("fk_{run}");
        assert!(svc
            .edit_preview(&id, change(&foreign, fk.clone()))
            .await
            .is_err());
        fk["targets"] = json!(["tenant", "id"]);
        commit(&foreign, fk).await;
        let mut check =
            json!({"operation":"check","columns":["cost"],"comparison":">=","bound":"0 OR TRUE"});
        let ck = format!("ck_{run}");
        assert!(svc
            .edit_preview(&id, change(&ck, check.clone()))
            .await
            .is_err());
        check["bound"] = json!("0");
        commit(&ck, check).await;
        let info = svc.run(&p, &pass, "metadata", &table).await.unwrap();
        assert_eq!(info["fields"].as_array().unwrap().len(), 5);
        assert!(!info["indexes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.as_str().unwrap().contains(&format!("old_{run}"))));
        assert!(svc.list_copies().unwrap().iter().any(|v| v["owner"] == id
            && v["kind"] == "design"
            && v["previousFields"].as_array().is_some_and(|f| f.len() == 5)));
        assert_eq!(info["references"].as_array().unwrap().len(), 2);
        assert_eq!(info["checks"].as_array().unwrap().len(), 1);
        let pk = json!({"operation":"primary","columns":["tenant","id"]});
        assert!(svc
            .edit_preview(&id, change("pk", pk.clone()))
            .await
            .is_err());
        // 旧表的 id 只有在与 tenant 组合时才唯一。不要为满足约束而改动现有行。
        let duplicate_name = format!("dup_{run}");
        let mut conflict = change(
            &duplicate_name,
            json!({"operation":"unique","columns":["id"]}),
        );
        conflict.table = obj("edit");
        let plan = svc.edit_preview(&id, conflict).await.unwrap();
        assert!(svc
            .edit_apply(plan["token"].as_str().unwrap(), &pass)
            .await
            .is_err());
        let info = svc.run(&p, &pass, "metadata", &obj("edit")).await.unwrap();
        assert!(!info["indexes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row.as_str().unwrap().contains(&duplicate_name)));
        let existing = svc
            .run(
                &p,
                &pass,
                "browse",
                &json!({"object":obj("edit"),"page":1,"size":50}).to_string(),
            )
            .await
            .unwrap();
        assert_eq!(existing["rows"].as_array().unwrap().len(), 2);
        let mut add_pk = change(&format!("pk_{run}"), pk);
        add_pk.table = obj("base");
        let token = svc.edit_preview(&id, add_pk).await.unwrap();
        svc.edit_apply(token["token"].as_str().unwrap(), &pass)
            .await
            .unwrap();
    }
    std::fs::remove_file(svc.db.0).unwrap();
}
