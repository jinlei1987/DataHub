use super::*;
use crate::{model::Profile, repository::Repository};
use std::{
    io::{Read, Write},
    net::TcpListener,
};

fn host(project: &str) -> Asset {
    Asset {
        project: project.into(),
        env: "dev".into(),
        kind: "ssh".into(),
        host: "127.0.0.1".into(),
        port: 22,
        user: "demo".into(),
        name: "SSH".into(),
        ..Default::default()
    }
}
fn model(provider: &str, endpoint: &str) -> Asset {
    Asset {
        kind: "model".into(),
        name: "模型".into(),
        env: "dev".into(),
        provider: provider.into(),
        endpoint: endpoint.into(),
        ..Default::default()
    }
}
#[test]
fn demo_project_round_trip() {
    let links = managed::Links::default();
    let path = std::env::temp_dir().join(format!("{}.sqlite", Uuid::new_v4()));
    let repo = Repository(path.clone());
    repo.init().unwrap();
    repo.init_ops().unwrap();
    let demo = "builtin:demo";
    repo.require_project(demo).unwrap();
    let profile = Profile {
        kind: "postgres".into(),
        host: "localhost".into(),
        name: "示例".into(),
        port: 5432,
        env: "local".into(),
        ..Default::default()
    };
    let db = repo.insert_project(&profile, None, demo).unwrap();
    let h = Uuid::new_v4();
    let d = Uuid::new_v4();
    save(&links, &repo, host(demo), h, "", false).unwrap();
    let docker = Asset {
        name: "Engine".into(),
        env: "dev".into(),
        kind: "docker".into(),
        project: demo.into(),
        via: h.to_string(),
        ..Default::default()
    };
    save(&links, &repo, docker, d, "", false).unwrap();
    let reopened = Repository(path.clone());
    let inv = reopened.ops_inventory().unwrap();
    assert_eq!(inv["projects"], json!([]));
    assert_eq!(inv["links"], json!([[db, ""]]));
    let docker = reopened.asset(&d.to_string(), "docker").unwrap();
    assert_eq!(docker.project, "");
    let mut ssh = reopened.docker_host(&docker).unwrap().unwrap();
    assert_eq!(ssh.id, h.to_string());
    ssh.name = "更新主机".into();
    save(&links, &reopened, ssh, h, "", false).unwrap();
    assert_eq!(
        reopened.asset(&h.to_string(), "ssh").unwrap().name,
        "更新主机"
    );
    let mut api = model("openai", "https://one.invalid/v1");
    api.project = demo.into();
    assert!(save(&links, &repo, api, Uuid::new_v4(), "", false).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_isolation() {
    let links = managed::Links::default();
    let path = std::env::temp_dir().join(format!("{}.sqlite", Uuid::new_v4()));
    let repo = Repository(path.clone());
    repo.init().unwrap();
    let profile = Profile {
        kind: "postgres".into(),
        host: "localhost".into(),
        name: "示例".into(),
        port: 5432,
        env: "local".into(),
        ..Default::default()
    };
    let db = repo.insert(&profile, None).unwrap();
    repo.init_ops().unwrap();
    repo.init_ops().unwrap();
    assert_eq!(repo.ops_inventory().unwrap()["links"], json!([]));
    let p = Uuid::new_v4().to_string();
    let q = Uuid::new_v4().to_string();
    repo.save_project(&p, "one", true).unwrap();
    repo.save_project(&q, "two", true).unwrap();
    for invalid in ["", "  ", "missing"] {
        assert!(repo.insert_project(&profile, None, invalid).is_err());
        assert!(repo.link_database(&db, invalid).is_err());
        assert!(save(&links, &repo, host(invalid), Uuid::new_v4(), "", false).is_err());
        let docker = Asset {
            kind: "docker".into(),
            name: "local".into(),
            project: invalid.into(),
            env: "local".into(),
            ..Default::default()
        };
        assert!(save(&links, &repo, docker, Uuid::new_v4(), "", false).is_err());
    }
    assert_eq!(repo.project_name("").unwrap(), "演示项目");
    repo.open()
        .unwrap()
        .execute("UPDATE dh_ops_project SET user_deleted=1 WHERE id=?1", [&q])
        .unwrap();
    assert!(repo.insert_project(&profile, None, &q).is_err());
    assert!(save(&links, &repo, host(&q), Uuid::new_v4(), "", false).is_err());
    repo.open()
        .unwrap()
        .execute("UPDATE dh_ops_project SET user_deleted=0 WHERE id=?1", [&q])
        .unwrap();
    assert_eq!(repo.list().unwrap().len(), 1);
    repo.link_database(&db, &p).unwrap();
    let h = Uuid::new_v4();
    save(&links, &repo, host(&p), h, "", false).unwrap();
    let mut docker = Asset {
        kind: "docker".into(),
        name: "Engine".into(),
        env: "prod".into(),
        project: p.clone(),
        via: h.to_string(),
        ..Default::default()
    };
    assert!(save(&links, &repo, docker.clone(), Uuid::new_v4(), "", false).is_err());
    docker.env = "dev".into();
    docker.project.clone_from(&q);
    assert!(save(&links, &repo, docker.clone(), Uuid::new_v4(), "", false).is_err());
    docker.project.clone_from(&p);
    save(&links, &repo, docker, Uuid::new_v4(), "", false).unwrap();
    let reopened = Repository(path.clone());
    let inv = reopened.ops_inventory().unwrap();
    assert_eq!(inv["links"], json!([[db, p]]));
    assert_eq!(inv["assets"].as_array().unwrap().len(), 2);
    assert!(!inv.to_string().contains("keyRef"));
    let fresh = repo.insert_project(&profile, None, &q).unwrap();
    assert!(repo.link_database(&fresh, "").is_err());
    assert!(repo.ops_inventory().unwrap()["links"]
        .as_array()
        .unwrap()
        .contains(&json!([fresh, q])));
    let mut legacy = host("");
    legacy.id = Uuid::new_v4().to_string();
    repo.open()
        .unwrap()
        .execute(
            "INSERT INTO dh_ops_asset(id,project_id,profile,key_ref) VALUES(?1,'',?2,'')",
            rusqlite::params![legacy.id, serde_json::to_string(&legacy).unwrap()],
        )
        .unwrap();
    legacy.name = "旧主机".into();
    let key = uuid(&legacy.id).unwrap();
    save(&links, &repo, legacy, key, "", false).unwrap();
    assert_eq!(repo.asset(&key.to_string(), "ssh").unwrap().name, "旧主机");
    let mut before = model("openai", "https://one.invalid/v1");
    before.id = Uuid::new_v4().to_string();
    before.key_ref = Uuid::new_v4().to_string();
    repo.store_asset(&mut before, None).unwrap();
    let mut after = before.clone();
    after.endpoint = "https://two.invalid/v1".into();
    assert!(save(&links, &repo, after, uuid(&before.id).unwrap(), "", false).is_err());
    assert!(!repo
        .ops_inventory()
        .unwrap()
        .to_string()
        .contains(&before.key_ref));
    std::fs::remove_file(path).unwrap();
}
#[test]
fn input_boundaries() {
    for v in ["-oProxyCommand", "a b", "x;id", "user@host", "/bad"] {
        let mut h = host("");
        h.host = v.into();
        assert!(h.check().is_err());
        let mut h = host("");
        h.user = v.into();
        assert!(h.check().is_err());
    }
    for val in [
        "file:///tmp/a",
        "https://name@demo.invalid",
        "https://demo.invalid/?key=value",
        "http://demo.invalid/#x",
    ] {
        assert!(model("openai", val).check().is_err());
    }
    let a = model("ollama", "http://demo.invalid/api/");
    assert!(!llm::allow_key(&llm::url(&a, false).unwrap()));
    assert_eq!(llm::url(&a, true).unwrap().path(), "/api/chat");
    assert!(docker::operation("delete", &"a".repeat(64)).is_err());
    assert!(docker::operation("start", "-a").is_err());
    for op in ["start", "stop", "restart"] {
        assert!(docker::operation(op, &"b".repeat(64))
            .unwrap()
            .change
            .is_some());
    }
}
#[tokio::test]
async fn model_protocols() {
    for provider in ["openai", "ollama"] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = model(
            provider,
            &format!("http://{}", listener.local_addr().unwrap()),
        );
        let open = provider == "openai";
        let server = std::thread::spawn(move || {
            for chat in [false, true] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(std::time::Duration::from_secs(4)))
                    .unwrap();
                let mut buf = Vec::new();
                loop {
                    let mut next = [0; 1024];
                    let n = socket.read(&mut next).unwrap();
                    assert!(n > 0);
                    buf.extend_from_slice(&next[..n]);
                    if let Some(end) = buf.windows(4).position(|v| v == b"\r\n\r\n") {
                        if !chat || serde_json::from_slice::<Value>(&buf[end + 4..]).is_ok() {
                            break;
                        }
                    }
                }
                let text = String::from_utf8(buf).unwrap();
                let path = match (open, chat) {
                    (true, false) => "GET /v1/models ",
                    (true, true) => "POST /v1/chat/completions ",
                    (false, false) => "GET /api/tags ",
                    (false, true) => "POST /api/chat ",
                };
                assert!(text.starts_with(path));
                assert!(text
                    .to_lowercase()
                    .contains("authorization: bearer fixture"));
                if chat {
                    let payload: Value =
                        serde_json::from_str(text.split_once("\r\n\r\n").unwrap().1).unwrap();
                    assert_eq!(
                        payload,
                        json!({"model":"demo","messages":[{"role":"user","content":"测试"}],"stream":false})
                    );
                }
                let data=json!({"models":[{"name":"demo"}],"data":[{"id":"demo"}],"message":{"content":"收到"},"choices":[{"message":{"content":"收到"}}]}).to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    data.len(),
                    data
                )
                .unwrap();
            }
        });
        let messages: Vec<llm::Message> =
            serde_json::from_value(json!([{"role":"user","content":"测试"}])).unwrap();
        assert_eq!(
            llm::request(&a, "fixture", "", &[]).await.unwrap()["models"],
            json!(["demo"])
        );
        assert_eq!(
            llm::request(&a, "fixture", "demo", &messages)
                .await
                .unwrap()["reply"],
            "收到"
        );
        server.join().unwrap()
    }
}

#[tokio::test]
#[ignore]
async fn ssh_fixture_credential_roundtrip() {
    let links = managed::Links::default();
    let (mut a, password, dir) = managed::tests::fixture();
    let repo = Repository(dir.join(format!("{}.sqlite", Uuid::new_v4())));
    repo.init().unwrap();
    repo.init_ops().unwrap();
    a.project = Uuid::new_v4().to_string();
    repo.save_project(&a.project, "ssh-fixture", true).unwrap();
    crate::project_keys::init(&repo).unwrap();
    crate::project_keys::unlock_fixture(&a.project);
    a.ssh.as_mut().unwrap().remember = true;
    // 使用临时服务事先给出的指纹，在隔离工作区完成首次登录。
    managed::connect(a.clone(), password.clone()).await.unwrap();
    let id = Uuid::new_v4();
    save(&links, &repo, a, id, &password, false).unwrap();
    let mut stored = repo.asset(&id.to_string(), "ssh").unwrap();
    let stored_project = stored.project.clone();
    let key = stored.key_ref.clone();
    let mut wrong = stored.clone();
    wrong.user = "different".into();
    let blocked = managed::prepare(&links, &repo, &mut wrong, "", false, None)
        .await
        .is_err();
    let verified = managed::prepare(&links, &repo, &mut stored, "", false, None).await;
    let private = !repo
        .ops_inventory()
        .unwrap()
        .to_string()
        .contains(&password);
    // 即使在途请求仍持有旧配置，轮换和取消记住后也不能再用缓存登录。
    save(&links, &repo, stored.clone(), id, &password, false).unwrap();
    let rotated = links.login(&stored, String::new()).await.is_err();
    stored = repo.asset(&id.to_string(), "ssh").unwrap();
    let replacement = stored.clone();
    let reloaded = links.login(&stored, String::new()).await.is_ok();
    stored.ssh.as_mut().unwrap().remember = false;
    save(&links, &repo, stored, id, "", false).unwrap();
    assert!(crate::project_keys::get(&stored_project, managed::STORE, &key).is_err());
    assert!(links.login(&replacement, String::new()).await.is_err());
    assert!(verified.is_ok() && blocked && private && rotated && reloaded);
}

#[tokio::test]
#[ignore]
async fn ssh_fixture_demo_project() {
    let links = managed::Links::default();
    let (mut a, password, dir) = managed::tests::fixture();
    let repo = Repository(dir.join(format!("{}.sqlite", Uuid::new_v4())));
    repo.init().unwrap();
    repo.init_ops().unwrap();
    a.project = "builtin:demo".into();
    a.ssh.as_mut().unwrap().remember = false;
    let tested = a.clone();
    managed::prepare(&links, &repo, &mut a, &password, false, Some(&tested))
        .await
        .unwrap();
    let id = Uuid::new_v4();
    save(&links, &repo, a, id, &password, false).unwrap();
    let mut saved = repo.asset(&id.to_string(), "ssh").unwrap();
    assert!(saved.project.is_empty() && saved.key_ref.is_empty());
    managed::prepare(&links, &repo, &mut saved, &password, false, None)
        .await
        .unwrap();
}
