use super::*;

async fn compose(
    e: &Engine,
    o: &Options,
    files: &[&str],
    env_files: &[&str],
    body: &[u8],
    tail: &[&str],
) -> Result<Vec<u8>> {
    let mut args = vec![
        "compose",
        "--project-directory",
        &o.directory,
        "-p",
        &o.project,
    ];
    for file in env_files {
        args.extend(["--env-file", *file]);
    }
    for file in files {
        args.extend(["-f", *file]);
    }
    args.extend_from_slice(tail);
    e.run(&args, body).await.map(|out| out.out)
}
async fn hash(e: &Engine, o: &Options, body: &[u8]) -> Result<String> {
    let out = compose(e, o, &["-"], &[], body, &["config", "--hash", &o.service])
        .await
        .map_err(|_| CHANGED)?;
    let raw = std::str::from_utf8(&out).map_err(|_| INVALID)?;
    let value = raw
        .trim()
        .strip_prefix(&format!("{} ", o.service))
        .ok_or(CHANGED)?;
    check_id(value)?;
    Ok(value.to_owned())
}
fn encode(data: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(data).map_err(|_| INVALID.into())
}

fn service_mut<'a>(model: &'a mut Value, o: &Options) -> Result<&'a mut Value> {
    model
        .get_mut("services")
        .and_then(|v| v.get_mut(&o.service))
        .filter(|v| v.is_object())
        .ok_or_else(|| CHANGED.into())
}
fn validate_service(s: &Value) -> Result<()> {
    if !s["image"].is_string()
        || s["privileged"] == true
        || [
            "build",
            "post_start",
            "pre_stop",
            "volumes_from",
            "develop",
            "provider",
            "devices",
            "profiles",
            "secrets",
            "configs",
            "use_api_socket",
        ]
        .iter()
        .any(|k| !s[k].is_null())
        || [&s["scale"], &s["deploy"]["replicas"]]
            .iter()
            .any(|n| !n.is_null() && n.as_u64() != Some(1))
        || s["deploy"]["mode"]
            .as_str()
            .is_some_and(|m| m != "replicated")
        || s["volumes"].as_array().is_some_and(|m| {
            m.iter()
                .any(|v| v["type"] == "volume" && v["source"].is_null())
        })
    {
        return Err(
            "该服务包含构建、特殊权限、生命周期钩子、多副本或无法还原的挂载，请使用原部署流程"
                .into(),
        );
    }
    if !s["labels"].is_null() && !s["labels"].is_object()
        || [SOURCE, ENV_SOURCE, TAG, PRIOR, PRIOR_TAG]
            .iter()
            .any(|k| !s["labels"][k].is_null())
    {
        return Err("服务标签格式无效或使用了 OpsHub 保留标签".into());
    }
    Ok(())
}

pub(super) async fn read(e: &Engine, o: &Options) -> Result<Value> {
    let bytes = compose(
        e,
        o,
        &source_files(&o.path)?,
        &environment_files(&o.env_files)?,
        o.text.as_bytes(),
        &["config", "--format", "json"],
    )
    .await
    .map_err(|_| {
        "无法合并 Compose 配置，请检查 YAML 和环境文件是否存在、读取权限、工作目录和环境变量"
    })?;
    let model: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if model["name"] != o.project {
        return Err(CHANGED.into());
    }
    Ok(model)
}

pub(super) async fn matches(e: &Engine, o: &Options, old: &Value, model: &Value) -> Result<bool> {
    let mut current = model.clone();
    let svc = service_mut(&mut current, o)?;

    let l = labels(old);
    // 运行中的版本可能已覆盖了 YAML 的镜像。只恢复由本功能添加的几个字段，
    // 再用 Compose 自己的服务哈希校验其余配置，拒绝带入尚未部署的变更。
    if !l[SOURCE].is_null() {
        svc["image"] = old["Image"].clone();
        for k in [TAG, SOURCE, ENV_SOURCE, PRIOR, PRIOR_TAG] {
            if !l[k].is_null() {
                svc["labels"][k] = label_value(string(l, k)?);
            }
        }
    }
    Ok(hash(e, o, &encode(&current)?).await? == l[HASH])
}

pub(super) async fn load(e: &Engine, o: &Options, old: &Value) -> Result<Value> {
    let model = read(e, o).await?;
    validate_service(&model["services"][&o.service])?;
    if !matches(e, o, old, &model).await? {
        return Err(CHANGED.into());
    }
    Ok(model)
}

// 快照会再次经过 Compose 插值，路径中的 $ 必须按字面量传入。
fn label_value(value: &str) -> Value {
    json!(value.replace('$', "$$"))
}

pub(super) async fn version(
    e: &Engine,
    o: &Options,
    base: &Value,
    version: &Value,
    previous: &Value,
) -> Result<Version> {
    let mut data = base.clone();
    let svc = service_mut(&mut data, o)?;
    svc["image"] = version["digest"].clone();
    let labels = &mut svc["labels"];
    labels[SOURCE] = label_value(&o.path);
    // 仅解析原配置时传 --env-file，部署和自动恢复使用已核对的快照。
    // 下次预览从标签恢复路径，不把文件内容写入标签。
    if !o.env_files.is_empty() {
        labels[ENV_SOURCE] = label_value(&o.env_files);
    }
    labels[TAG] = version["image"].clone();
    if !previous.is_null() {
        labels[PRIOR] = previous["digest"].clone();
        labels[PRIOR_TAG] = previous["image"].clone();
    }
    let body = encode(&data)?;
    Ok(Version {
        hash: hash(e, o, &body).await?,
        body,
        image: string(version, "digest")?.to_owned(),
        health: version["health"] == true,
    })
}

pub(super) async fn deploy(e: &Engine, o: &Options, version: &Version) -> Result<()> {
    // 不重新从磁盘求值，不向依赖传播重启，也不构建、拉取或清理无关容器。
    compose(
        e,
        o,
        &["-"],
        &[],
        &version.body,
        &[
            "up",
            "-d",
            "--no-deps",
            "--no-build",
            "--pull",
            "never",
            "--remove-orphans=false",
            &o.service,
        ],
    )
    .await?;
    Ok(())
}

// 服务哈希只覆盖服务定义。顶层卷名和网络名仍需和运行中的真实绑定核对，
// 以免改了项目级配置后把数据指向新的空卷，或让 Compose 重建共享网络。
pub(super) fn bind_existing(model: &mut Value, o: &Options, old: &Value) -> Result<()> {
    let svc = &model["services"][&o.service];
    let live = old["Networks"].as_object().ok_or(INVALID)?;
    if let Some(nets) = svc["networks"].as_object() {
        if live.len() != nets.len()
            || nets.keys().any(|key| {
                model["networks"][key]["name"]
                    .as_str()
                    .is_none_or(|name| !live.contains_key(name))
            })
        {
            return Err("服务网络与现有连接不符，已停止切换".into());
        }
    } else if !matches!(
        svc["network_mode"].as_str(),
        Some("none" | "bridge" | "host")
    ) {
        return Err("无法确认服务网络，请使用原部署流程".into());
    }
    let mounts = old["Mounts"].as_array().ok_or(INVALID)?;
    for mount in svc["volumes"].as_array().into_iter().flatten() {
        if mount["type"] == "volume" {
            let key = string(mount, "source")?;
            let name = string(&model["volumes"][key], "name")?;
            if !mounts
                .iter()
                .any(|m| m["Name"] == name && m["Destination"] == mount["target"])
            {
                return Err("项目卷名或挂载目标发生变化，已停止切换".into());
            }
        }
    }
    // 仅运行时快照声明为 external，原项目仍拥有这些资源。
    for key in ["networks", "volumes"] {
        if let Some(defs) = model.get_mut(key).and_then(Value::as_object_mut) {
            for value in defs.values_mut() {
                *value = json!({"external":true,"name":string(value,"name")?});
            }
        }
    }
    Ok(())
}
