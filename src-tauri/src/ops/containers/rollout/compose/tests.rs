use super::*;

#[test]
fn compose_rollout_confirmation() {
    let id = "1".repeat(64);
    let mut o = Options {
        path: "/demo/base.yaml,/demo/dev.yml".into(),
        ..Default::default()
    };
    for action in [
        "composeTarget",
        "composeUpdatePreview",
        "composeRollbackPreview",
        "composeUpdate",
        "composeRollback",
    ] {
        assert!(verb(action, "", &o).is_err());
        assert_eq!(
            verb(action, &id, &o).unwrap().is_some(),
            action != "composeTarget"
        );
    }
    o.directory.push('\n');
    assert!(verb("composeUpdate", &id, &o).is_err());
}

#[test]
fn compose_rollout_sources() {
    let paths = "/svc/z base.yml,/svc/环境/dev.yaml,/svc/z base.yml";
    assert_eq!(
        source_files(paths).unwrap(),
        ["/svc/z base.yml", "/svc/环境/dev.yaml", "/svc/z base.yml"]
    );
    assert_eq!(
        source_description(paths, "").unwrap(),
        "1. /svc/z base.yml\n2. /svc/环境/dev.yaml\n3. /svc/z base.yml"
    );
    assert_eq!(source_files("-").unwrap(), ["-"]);
    for invalid in [
        "",
        "/a.yaml,",
        "/a.yaml,-",
        "-,/a.yaml",
        "/a.yaml,relative.yml",
        "/a.yaml,/bad.env",
        "/a.yaml,,/b.yml",
        "/a.yaml,/b\n.yml",
        "/dir,extra/file.yaml",
    ] {
        assert!(source_files(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn compose_rollout_environment_sources() {
    let paths = "/app/z.env,/app/环境/.env local,/app/z.env";
    assert_eq!(
        environment_files(paths).unwrap(),
        ["/app/z.env", "/app/环境/.env local", "/app/z.env"]
    );
    assert_eq!(source_description("-", paths).unwrap(),
        "原配置来自标准输入\n环境文件（按加载顺序）\n1. /app/z.env\n2. /app/环境/.env local\n3. /app/z.env");
    assert_eq!(environment_source(&json!({})).unwrap(), "");
    assert_eq!(
        environment_source(&json!({ENV_FILES:"/app/.env.dev"})).unwrap(),
        "/app/.env.dev"
    );
    assert_eq!(
        environment_source(&json!({FILES:"-",SOURCE:"-",ENV_SOURCE:paths})).unwrap(),
        paths
    );
    for invalid in [
        "",
        "-",
        "local.env",
        "/a,,/b",
        "/a,relative",
        "/a\n/b",
        "/a,-",
    ] {
        assert!(environment_source(&json!({ENV_FILES:invalid})).is_err());
    }
    assert!(environment_source(&json!({ENV_SOURCE: paths})).is_err());
    assert!(environment_source(
        &json!({FILES:"-",SOURCE:"-",ENV_FILES:"/app/.env",ENV_SOURCE: paths})
    )
    .is_err());
}

const ENV_BASE: &str = "OPSHUB_FIXTURE_MODE=private-base\n";
const ENV_DEV: &str = "OPSHUB_FIXTURE_MODE='private-dev$LITERAL'\n";

async fn reject_env_changes(e: &Engine, o: &mut Options, id: &str, old: &Value) -> Result<()> {
    let paths = o.env_files.clone();
    let (base, dev) = paths.split_once(',').ok_or(INVALID)?;
    for mismatch in [format!("{dev},{base}"), base.to_owned(), String::new()] {
        o.env_files = mismatch;
        if execute(e, "composeUpdate", id, o).await.err().as_deref() != Some(STALE) {
            return Err("应拒绝环境文件路径或顺序变化".into());
        }
    }
    o.env_files = paths.clone();
    let hidden = format!("{dev}.hidden");
    std::fs::rename(dev, &hidden).map_err(|_| INVALID)?;
    let missing = execute(e, "composeUpdate", id, o).await;
    std::fs::rename(&hidden, dev).map_err(|_| INVALID)?;
    if missing.is_ok() {
        return Err("缺少环境文件时不得继续".into());
    }
    std::fs::write(dev, ENV_BASE).map_err(|_| INVALID)?;
    let diff = execute(e, "composeCompare", id, o).await;
    let changed = execute(e, "composeUpdate", id, o).await;
    std::fs::write(dev, ENV_DEV).map_err(|_| INVALID)?;
    let diff = diff?;
    if diff["matches"] != false
        || diff["rows"][5]["changed"] != true
        || diff.to_string().contains("private-")
    {
        return Err("未识别变量差异".into());
    }
    if changed.err().as_deref() != Some(CHANGED)
        || snapshot(&inspect_container(e, id).await?) != snapshot(old)
    {
        return Err("环境变量发生变化时应保留原服务".into());
    }
    Ok(())
}

const OVERRIDE: &str = "services:\n  web:\n    environment:\n      DEMO: private-overlay\n";
async fn rejected_changes(e: &Engine, o: &mut Options, id: &str, old: &Value) -> Result<()> {
    // 测试只修改本次创建的临时文件，随后恢复并继续做正常更新。
    let paths = o.path.clone();
    let (base, overlay) = paths.split_once(',').ok_or(INVALID)?;
    o.path = format!("{overlay},{base}");
    let reversed = execute(e, "composeUpdate", id, o).await;
    o.path = paths.clone();
    if reversed.err().as_deref() != Some(STALE) {
        return Err("应拒绝文件顺序变化".into());
    }
    let hidden = format!("{overlay}.hidden");
    std::fs::rename(overlay, &hidden).map_err(|_| INVALID)?;
    let missing = execute(e, "composeUpdate", id, o).await;
    std::fs::rename(&hidden, overlay).map_err(|_| INVALID)?;
    if missing.is_ok() {
        return Err("缺少覆盖文件时不得继续".into());
    }
    std::fs::write(overlay, OVERRIDE.replace("private-overlay", "modified"))
        .map_err(|_| INVALID)?;
    let changed = execute(e, "composeUpdate", id, o).await;
    std::fs::write(overlay, OVERRIDE).map_err(|_| INVALID)?;
    if changed.err().as_deref() != Some(CHANGED)
        || snapshot(&inspect_container(e, id).await?) != snapshot(old)
    {
        return Err("覆盖文件发生变化时应保留原服务".into());
    }
    Ok(())
}

async fn fixture_image(e: &Engine, name: &str, fail: bool) -> Result<String> {
    let cmd = if fail {
        "touch /tmp/broken"
    } else {
        "touch /tmp/ready"
    };
    let out = e
        .run(
            &[
                "run",
                "--pull=never",
                "-d",
                "--network",
                "none",
                "--name",
                name,
                "alpine:latest",
                "sh",
                "-c",
                cmd,
            ],
            &[],
        )
        .await?;
    let id = std::str::from_utf8(&out.out).unwrap().trim();
    check_id(id)?;
    let r = async {
        e.run(&["wait", id], &[]).await?;
        let out = e
            .run(&["commit", "--change", "ENV ADDITION=demo", id], &[])
            .await?;
        Ok(digest(std::str::from_utf8(&out.out).unwrap().trim())?.to_owned())
    }
    .await;
    e.run(&["rm", id], &[]).await?;
    r
}

fn authorize(o: &mut Options, preview: &Value) -> Result<()> {
    o.revision = string(preview, "revision")?.into();
    o.ids = ["current", "next"]
        .iter()
        .map(|k| Ok(digest(string(&preview[k], "digest")?)?[7..].into()))
        .collect::<Result<_>>()?;
    Ok(())
}

async fn cycle(e: &Engine, o: &mut Options, fail: bool) -> Result<()> {
    let id = member(e, o).await?;
    let sibling = Options {
        project: o.project.clone(),
        service: "worker".into(),
        ..Default::default()
    };
    let other = member(e, &sibling).await?;
    let untouched = inspect_container(e, &other).await?;
    let old = inspect_container(e, &id).await?;
    o.name = cname(&old)?.into();
    let overview = observe::project(e, &o.project).await?;
    let rows = overview["rows"].as_array().ok_or(INVALID)?;
    let web = rows
        .iter()
        .find(|row| row["id"] == id)
        .ok_or("未识别服务")?;
    if rows.len() != 2
        || web["service"] != "web"
        || web["depends"][0]["name"] != "worker"
        || overview.to_string().contains("private-")
        || observe::diagnose(e, &id).await?["state"] != "running"
    {
        return Err("项目拓扑或诊断结果不符".into());
    }
    let comparison = execute(e, "composeCompare", &id, o).await?;
    if comparison["matches"] != true || comparison.to_string().contains("private-") {
        return Err("配置核对或脱敏失败".into());
    }
    let metadata = execute(e, "composeTarget", &id, &Options::default()).await?;
    if metadata["path"] != o.path
        || metadata["service"] != "web"
        || metadata["envFiles"] != o.env_files
        || metadata.to_string().contains("private-")
    {
        return Err("配置来源不符".into());
    }
    let preview = execute(e, "composeUpdatePreview", &id, o).await?;
    if preview.to_string().contains("private-") || preview["next"]["digest"] != o.image {
        return Err("预览不符".into());
    }
    if preview["changes"] != json!(["默认环境变量"]) {
        return Err("应只提示镜像默认环境变量变化".into());
    }
    authorize(o, &preview)?;
    o.ids.swap(0, 1);
    if execute(e, "composeUpdate", &id, o).await.err().as_deref() != Some(STALE) {
        return Err("应拒绝错误镜像".into());
    }
    o.ids.swap(0, 1);
    if o.path.contains(',') {
        rejected_changes(e, o, &id, &old).await?;
    } else if fail {
        let saved = o.text.clone();
        o.text = saved.replace("private-demo", "modified");
        if execute(e, "composeUpdate", &id, o).await.err().as_deref() != Some(CHANGED) {
            return Err("应拦截环境变化".into());
        }
        o.text = saved;
    }
    if !o.env_files.is_empty() {
        reject_env_changes(e, o, &id, &old).await?;
    }
    let db =
        crate::repository::Repository(std::path::Path::new(&o.directory).join("history.sqlite"));
    db.init_ops()?;
    let journal = Journal {
        db: &db,
        scope: o.project.clone(),
    };
    let updated = execute_with_log(e, "composeUpdate", &id, o, Some(&journal)).await?;
    let recorded = journal.list(0)?;
    if recorded["rows"][0]["status"] != if fail { 3 } else { 1 }
        || recorded["rows"][0]["created"] != updated["created"]
        || recorded.to_string().contains("private-")
    {
        return Err("更新记录与实际容器不一致".into());
    }
    let active = string(&updated, "created")?;
    if o.path.contains(',')
        && env(&inspect_container(e, active).await?["Config"])?
            .get("DEMO")
            .map(String::as_str)
            != Some("private-overlay")
    {
        return Err("未保留覆盖文件中的配置".into());
    }
    if !o.env_files.is_empty() {
        let running = inspect_container(e, active).await?;
        if env(&running["Config"])?.get("MODE").map(String::as_str) != Some("private-dev$LITERAL")
            || labels(&running).to_string().contains("private-")
            || target(&running)?["envFiles"] != o.env_files
        {
            return Err("环境文件覆盖顺序或快照标签不符".into());
        }
    }
    let restored = if fail {
        if updated["failed"] != true {
            return Err("健康检查失败未触发恢复".into());
        }
        active.to_owned()
    } else {
        if inspect_container(e, active).await?["Image"] != o.image {
            return Err("镜像未切换".into());
        }
        // 核对真实列表中仍使用原文件的 worker 和已切到快照的 web 混合出现的情况。
        let listing = e
            .run(
                &[
                    "compose",
                    "ls",
                    "--all",
                    "--format",
                    "json",
                    "--filter",
                    &format!("name={}", o.project),
                ],
                &[],
            )
            .await?;
        let mut projects: Vec<Value> = serde_json::from_slice(&listing.out).map_err(|_| INVALID)?;
        projects.retain(|p| p["Name"] == o.project);
        if projects.len() != 1 {
            return Err("未找到隔离项目".into());
        }
        // 同时覆盖所有服务都使用快照的项目。
        projects.push(json!({"Name":o.project,"ConfigFiles":"-"}));
        resolve_sources(e, &mut projects).await?;
        if projects.iter().any(|p| p["ConfigFiles"] != o.path) {
            return Err("未保留项目路径".into());
        }
        o.image.clear();
        let preview = execute(e, "composeRollbackPreview", active, o).await?;
        authorize(o, &preview)?;
        let result = execute_with_log(e, "composeRollback", active, o, Some(&journal)).await?;
        let history = journal.list(0)?;
        if history["rows"][0]["rollback"] != true
            || history["rows"][0]["beforeId"] != history["rows"][1]["afterId"]
            || history["rows"][0]["afterId"] != history["rows"][1]["beforeId"]
        {
            return Err("回滚记录版本不符".into());
        }
        string(&result, "created")?.to_owned()
    };
    let after = inspect_container(e, &restored).await?;
    if env(&after["Config"])? != env(&old["Config"])?
        || restored == id
        || old["Image"] != after["Image"]
        || state(&after)? != "running"
        || target(&after)?["path"] != o.path
        || target(&after)?["envFiles"] != o.env_files
    {
        return Err("未恢复原版本".into());
    }
    if member(e, &sibling).await? != other
        || untouched["State"] != inspect_container(e, &other).await?["State"]
    {
        return Err("依赖服务被改变".into());
    }
    Ok(())
}

async fn fixture(fail: bool, multi: bool, use_env: bool) {
    assert_eq!(
        std::env::var("OPSHUB_DOCKER_TEST").as_deref(),
        Ok("isolated")
    );
    let e = Engine::Local;
    let name = format!("dev-opshub-{}", uuid::Uuid::new_v4());
    let directory = std::env::temp_dir().join(&name);
    std::fs::create_dir(&directory).unwrap();
    let directory = directory.canonicalize().unwrap();
    let yaml = r#"services:
  worker:
    image: alpine:latest
    network_mode: none
    command: ["sleep", "180"]
    stop_grace_period: 1s
  web:
    image: alpine:latest
    network_mode: none
    depends_on: [worker]
    stop_grace_period: 1s
    environment:
      DEMO: "private-demo"
    command: ["sleep", "180"]
    healthcheck:
      test: ["CMD", "test", "!", "-f", "/tmp/broken"]
      interval: 1s
      retries: 1
      timeout: 1s
"#;
    // 文件场景在自建的内部网络上验证共享网络未被替换，粘贴场景保持无网络。
    let mut network = None;
    let yaml = if fail {
        yaml.to_owned()
    } else {
        let result = e
            .run(&["network", "create", "--internal", &name], &[])
            .await
            .unwrap();
        let id = std::str::from_utf8(&result.out).unwrap().trim();
        check_id(id).unwrap();
        network = Some(id.to_owned());
        format!(
            "{}networks:\n  default:\n    name: {name}\n    external: true\n",
            yaml.replace("    network_mode: none\n", "")
        )
    };
    let env_base = directory.join("z-base.env");
    let env_dev = directory.join("开发 $OPSHUB_TEST override.env");
    let yaml = if use_env {
        std::fs::write(&env_base, ENV_BASE).unwrap();
        std::fs::write(&env_dev, ENV_DEV).unwrap();
        yaml.replace(
            "    environment:\n",
            "    environment:\n      MODE: ${OPSHUB_FIXTURE_MODE:?missing}\n",
        )
    } else {
        yaml
    };
    let file = directory.join("compose.yaml");
    std::fs::write(&file, &yaml).unwrap();
    let stdin = fail && !multi;
    let overlay = directory.join("开发 $OPSHUB_TEST override.yml");
    if multi {
        std::fs::write(&overlay, OVERRIDE).unwrap();
    }
    let first = if stdin { "-" } else { file.to_str().unwrap() };
    let image = fixture_image(&e, &format!("{name}-seed"), fail)
        .await
        .unwrap();
    let mut o = Options {
        directory: directory.to_str().unwrap().into(),
        env_files: if use_env {
            format!("{},{}", env_base.display(), env_dev.display())
        } else {
            String::new()
        },
        path: if multi {
            format!("{first},{}", overlay.display())
        } else {
            first.into()
        },
        text: if stdin {
            yaml.to_owned()
        } else {
            String::new()
        },
        project: name.clone(),
        service: "web".into(),
        image: image.clone(),
        ..Default::default()
    };
    let outcome = async {
        let mut args = vec![
            "compose",
            "--project-directory",
            &o.directory,
            "-p",
            &name,
            "-f",
            first,
        ];
        if multi {
            args.extend(["-f", overlay.to_str().unwrap()]);
        }
        if use_env {
            args.extend([
                "--env-file",
                env_base.to_str().unwrap(),
                "--env-file",
                env_dev.to_str().unwrap(),
            ]);
        }
        args.extend(["up", "-d", "--no-build", "--pull", "never"]);
        e.run(&args, o.text.as_bytes()).await?;
        cycle(&e, &mut o, fail).await
    }
    .await;
    let ids = e
        .run(
            &[
                "ps",
                "-aq",
                "--no-trunc",
                "--filter",
                &format!("label={PROJECT}={name}"),
            ],
            &[],
        )
        .await
        .unwrap();
    for id in std::str::from_utf8(&ids.out).unwrap().lines() {
        check_id(id).unwrap();
        e.run(&["rm", "-f", id], &[]).await.unwrap();
    }
    if let Some(id) = network {
        e.run(&["network", "rm", &id], &[]).await.unwrap();
    }
    e.run(&["image", "rm", "--no-prune", &image], &[])
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), yaml);
    std::fs::remove_file(file).unwrap();
    if multi {
        assert_eq!(std::fs::read_to_string(&overlay).unwrap(), OVERRIDE);
        std::fs::remove_file(overlay).unwrap();
    }
    if use_env {
        for (path, data) in [(env_base, ENV_BASE), (env_dev, ENV_DEV)] {
            assert_eq!(std::fs::read_to_string(&path).unwrap(), data);
            std::fs::remove_file(path).unwrap();
        }
    }
    let history = directory.join("history.sqlite");
    if history.exists() {
        std::fs::remove_file(history).unwrap();
    }
    std::fs::remove_dir(directory).unwrap();
    outcome.unwrap();
}

#[tokio::test]
#[ignore]
async fn docker_fixture_compose_rollout_file() {
    fixture(false, false, false).await
}
#[tokio::test]
#[ignore]
async fn docker_fixture_compose_rollout_stdin() {
    fixture(true, false, false).await
}

#[test]
fn compose_rollout_shared_resources() {
    let o = Options {
        service: "web".into(),
        ..Default::default()
    };
    let config = json!({"services":{"web":{"networks":{"default":null},"volumes":[{"type":"volume","source":"data","target":"/data"}]}},"networks":{"default":{"name":"store_default"}},"volumes":{"data":{"name":"store_db"}}});
    let old = json!({"Networks":{"store_default":{}},"Mounts":[{"Name":"store_db","Destination":"/data"}]});
    let mut model = config.clone();
    model::bind_existing(&mut model, &o, &old).unwrap();
    assert_eq!(model["networks"]["default"]["external"], true);
    assert_eq!(model["volumes"]["data"]["external"], true);
    for (kind, key) in [("networks", "default"), ("volumes", "data")] {
        let mut modified = config.clone();
        modified[kind][key]["name"] = json!("other");
        assert!(model::bind_existing(&mut modified, &o, &old).is_err());
    }
}

#[tokio::test]
#[ignore]
async fn docker_fixture_compose_rollout_multi_manual() {
    fixture(false, true, false).await
}

#[tokio::test]
#[ignore]
async fn docker_fixture_compose_rollout_multi_unhealthy() {
    fixture(true, true, false).await
}

#[tokio::test]
#[ignore]
async fn docker_fixture_compose_rollout_env_manual() {
    fixture(false, true, true).await
}

#[tokio::test]
#[ignore]
async fn docker_fixture_compose_rollout_env_unhealthy() {
    fixture(true, false, true).await
}
