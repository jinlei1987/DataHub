use super::*;
use std::env;
fn profile(kind: &str, port: u16) -> Profile {
    Profile {
        name: kind.into(),
        kind: kind.into(),
        env: "dev".into(),
        host: "127.0.0.1".into(),
        port,
        database: "test".into(),
        username: String::new(),
        server: String::new(),
        tls: false,
    }
}
fn service() -> Service {
    let db = Repository(env::temp_dir().join(format!("datahub-{}.sqlite", uuid::Uuid::new_v4())));
    Service {
        db,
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
#[tokio::test]
async fn production_guard() {
    let mut p = profile("postgres", 5432);
    p.env = "prod".into();
    let err = service()
        .run(&p, "", "query", "SELECT 1")
        .await
        .unwrap_err();
    assert!(err.contains("生产"));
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
    for key in ["", "*", "foo?", "a\nb"] {
        assert!(recycle::check_target(&p, key).is_err());
    }
    p.env = "prod".into();
    assert!(recycle::check_target(&p, "a").is_err());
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
    let pass = env::var("DATAHUB_GUARD_PASSWORD").unwrap();
    assert!(!pass.is_empty());
    let id = svc.db.insert(&p, None).unwrap();
    svc.sessions
        .lock()
        .unwrap()
        .insert(id.clone(), pass.clone());
    let mut conn = adapters::redis_connection(&p, &pass).await.unwrap();
    let key = format!("datahub:test:{}", uuid::Uuid::new_v4());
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
    svc.db.init().unwrap();
    let run = env::var("DATAHUB_RUN_ID").unwrap();
    assert!(run.chars().all(|c| c.is_ascii_alphanumeric()) && run.len() == 11);
    let register = |kind, port, key| {
        let mut p = profile(kind, port);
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
