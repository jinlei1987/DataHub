use super::*;

#[test]
fn lifecycle_lock_releases_on_drop() {
    let guard = Lifecycle::enter("fixture").unwrap();
    assert!(Lifecycle::enter("fixture").is_err());
    assert!(Lifecycle::enter("fixture-2").is_ok());
    drop(guard);
    assert!(Lifecycle::enter("fixture").is_ok());
}

#[test]
fn preview_guards() {
    let id = "a".repeat(64);
    for action in [
        "updatePreview",
        "rollbackPreview",
        "updateImage",
        "rollback",
    ] {
        assert!(verb(action, "", &Options::default()).is_err());
        assert_eq!(
            verb(action, &id, &Options::default()).unwrap().is_none(),
            action.ends_with("Preview")
        );
    }
    assert!(independent(&json!({"HostConfig":{"AutoRemove":true}})).is_err());
    assert!(independent(&json!({"HostConfig":{"AutoRemove":false},"Config":{"Labels":{"com.docker.compose.project":"demo"}}})).is_err());
    assert!(ports(&json!({"PortBindings":{"80/tcp":[{"HostIp":"","HostPort":""}]}})).is_err());
    let v = json!({"HostConfig":{"Binds":["data:/data"]},"Mounts":[{"Type":"volume","Name":"data","Destination":"/data"}]});
    assert!(bindings(&v, &json!({"Volumes":{"/data":{}}})).is_ok());
    assert!(bindings(&v, &json!({"Volumes":{"/other":{}}})).is_err());
    assert!(env(&json!({"Env":["X=a","X=b"]})).is_err());
}

async fn exercise(e: &Engine, id: &str, name: &str, image: &str, fail: bool) -> Result<()> {
    if fail {
        e.run(&["exec", id, "touch", "/tmp/ok"], &[]).await?;
    }
    let mut opts = Options {
        name: name.into(),
        image: image.into(),
        ..Default::default()
    };
    let info = execute(e, "updatePreview", id, &opts).await?;
    if info.to_string().contains("fixture-private") {
        return Err("预览泄露环境变量".into());
    }
    if !fail
        && (info["current"]["digest"] == info["next"]["digest"]
            || info["next"]["variables"].as_u64()
                != info["current"]["variables"].as_u64().map(|n| n + 1))
    {
        return Err("未检测到镜像或环境变化".into());
    }
    opts.ids
        .push(digest(string(&info["next"], "digest")?)?[7..].into());
    if execute(e, "updateImage", id, &opts).await.err().as_deref() != Some(STALE) {
        return Err("需要拒绝过期预览".into());
    }
    opts.revision = string(&info, "revision")?.into();
    let updated = execute(e, "updateImage", id, &opts).await;
    if fail {
        let err = updated.err().ok_or("未触发恢复")?;
        if !err.contains("健康检查失败，已恢复") {
            return Err(err);
        }
    } else {
        let result = updated?;
        let new = string(&result, "created")?;
        let active = inspect(e, new).await?;
        if active["Image"] != image
            || cname(&active)? != name
            || state(&active)? != "running"
            || env(&active["Config"])?
                .get("FIXTURE_MODE")
                .map(String::as_str)
                != Some("fixture-private")
        {
            return Err(INVALID.into());
        }
        let preview = execute(e, "rollbackPreview", new, &Options::default()).await?;
        let rollback = Options {
            name: name.into(),
            revision: string(&preview, "revision")?.into(),
            ids: vec![
                digest(string(&preview["next"], "digest")?)?[7..].into(),
                id.into(),
            ],
            ..Default::default()
        };
        let result = execute(e, "rollback", new, &rollback).await?;
        if result["created"] != id || state(&inspect(e, new).await?)? != "exited" {
            return Err(INVALID.into());
        }
    }
    let restored = inspect(e, id).await?;
    if cname(&restored)? != name
        || state(&restored)? != "running"
        || restart(&restored)? != "always"
    {
        return Err("未恢复初始状态".into());
    }
    Ok(())
}

async fn fixture(fail: bool) {
    assert_eq!(
        std::env::var("OPSHUB_DOCKER_TEST").as_deref(),
        Ok("isolated")
    );
    let name = format!("dev-opshub-{}", uuid::Uuid::new_v4());
    let label = format!("opshub.fixture={name}");
    let e = Engine::Local;
    let mut args = vec![
        "run",
        "-d",
        "--pull=never",
        "--restart=always",
        "--network",
        "none",
        "--name",
        &name,
        "--label",
        &label,
        "-e",
        "FIXTURE_MODE=fixture-private",
    ];
    if fail {
        args.extend([
            "--health-cmd",
            "test -f /tmp/ok",
            "--health-interval",
            "1s",
            "--health-retries",
            "1",
            "--health-timeout",
            "1s",
        ]);
    }
    args.extend(["alpine:latest", "sleep", "180"]);
    let output = e.run(&args, &[]).await.unwrap();
    let id = std::str::from_utf8(&output.out).unwrap().trim();
    check_id(id).unwrap();
    // 以本次隔离容器生成无标签镜像，验证真实镜像 ID 变化和新增默认变量。
    let image = if fail {
        String::from("alpine:latest")
    } else {
        let change = e
            .run(&["commit", "--change", "ENV OPSHUB_NEW=1", id], &[])
            .await
            .unwrap();
        digest(std::str::from_utf8(&change.out).unwrap().trim())
            .unwrap()
            .to_owned()
    };
    let outcome = exercise(&e, id, &name, &image, fail).await;
    // 仅清理带本次随机标签的完整 ID，包含健康检查失败后保留的候选容器。
    let output = e
        .run(
            &[
                "ps",
                "-aq",
                "--no-trunc",
                "--filter",
                &format!("label={label}"),
            ],
            &[],
        )
        .await
        .unwrap();
    for owned in std::str::from_utf8(&output.out).unwrap().lines() {
        check_id(owned).unwrap();
        e.run(&["rm", "-f", owned], &[]).await.unwrap();
    }
    if !fail {
        e.run(&["image", "rm", "--no-prune", &image], &[])
            .await
            .unwrap();
    }
    outcome.unwrap();
}
#[tokio::test]
#[ignore]
async fn docker_fixture_release_manual() {
    fixture(false).await
}
#[tokio::test]
#[ignore]
async fn docker_fixture_release_unhealthy() {
    fixture(true).await
}
