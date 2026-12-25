//! 独立容器与 Compose 服务更新。原始配置、环境变量、命令行和挂载源仅在 Rust 和目标引擎之间传递。
use super::*;
use std::collections::BTreeMap;
pub(super) mod compose;
mod create;
mod switch;
#[cfg(test)]
mod tests;
const INVALID: &str = "无法完整识别容器配置，已停止更新";
const STALE: &str = "容器、镜像或配置已变化，请重新预览";
const PREVIOUS: &str = "io.opshub.previous";
const BACKUP: &str = "io.opshub.backup";
const ORIGINAL: &str = "io.opshub.original";
const RESTART: &str = "io.opshub.restart";
const REFERENCE: &str = "io.opshub.reference";

fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(|| INVALID.into())
}
fn digest(s: &str) -> Result<&str> {
    check_id(s.strip_prefix("sha256:").ok_or(INVALID)?)?;
    Ok(s)
}
fn cname(v: &Value) -> Result<&str> {
    resources::name(string(v, "Name")?.strip_prefix('/').ok_or(INVALID)?)
}
fn state(v: &Value) -> Result<&str> {
    string(&v["State"], "Status")
}
fn labels(v: &Value) -> &Value {
    &v["Config"]["Labels"]
}
fn independent(v: &Value) -> Result<()> {
    if !labels(v)["com.docker.compose.project"].is_null()
        || !labels(v)["com.docker.swarm.service.id"].is_null()
    {
        return Err("请通过 Compose 或 Swarm 更新受管服务".into());
    }
    if v["HostConfig"]["AutoRemove"] != false {
        return Err("自动删除容器无法保留旧版本，已停止".into());
    }
    Ok(())
}
async fn inspect(e: &Engine, id: &str) -> Result<Value> {
    let data = inspect_container(e, id).await?;
    independent(&data)?;
    Ok(data)
}
async fn inspect_container(e: &Engine, id: &str) -> Result<Value> {
    check_id(id)?;
    const FIELDS: &str = concat!(
        r#"{"Id":{{json .Id}},"Name":{{json .Name}},"Image":{{json .Image}},"#,
        r#""State":{"Status":{{json .State.Status}},"StartedAt":{{json .State.StartedAt}}},"#,
        r#""Mounts":{{json .Mounts}},"Config":{{json .Config}},"HostConfig":{{json .HostConfig}},"#,
        r#""Networks":{{json .NetworkSettings.Networks}}}"#
    );
    let out = e
        .run(&["container", "inspect", "--format", FIELDS, id], &[])
        .await?;
    let mut data: Value = serde_json::from_slice(&out.out).map_err(|_| INVALID)?;
    // Mounts 来自 Docker 的映射表，顺序可能在相邻两次 inspect 之间变化。
    data["Mounts"]
        .as_array_mut()
        .ok_or(INVALID)?
        .sort_by(|a, b| a["Destination"].as_str().cmp(&b["Destination"].as_str()));
    if data["Id"] != id {
        return Err(STALE.into());
    }
    digest(string(&data, "Image")?)?;
    Ok(data)
}
fn restart(v: &Value) -> Result<String> {
    let policy = &v["HostConfig"]["RestartPolicy"];
    match string(policy, "Name")? {
        "always" | "unless-stopped" | "no" => Ok(string(policy, "Name")?.into()),
        "on-failure" => Ok(format!(
            "on-failure:{}",
            policy["MaximumRetryCount"].as_u64().ok_or(INVALID)?
        )),
        _ => Err(INVALID.into()),
    }
}
fn env(v: &Value) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    if v["Env"].is_null() {
        return Ok(out);
    }
    for item in v["Env"].as_array().ok_or(INVALID)? {
        let (name, value) = item
            .as_str()
            .ok_or(INVALID)?
            .split_once('=')
            .ok_or(INVALID)?;
        if name.is_empty() || out.insert(name.to_owned(), value.to_owned()).is_some() {
            return Err(INVALID.into());
        }
    }
    Ok(out)
}

fn ports(h: &Value) -> Result<Vec<String>> {
    let mut rows = Vec::new();
    if h["PublishAllPorts"] == true {
        return Err("自动发布端口可能改变访问地址，无法直接更新".into());
    }
    if let Some(bindings) = h["PortBindings"].as_object() {
        for (port, addrs) in bindings {
            for addr in addrs.as_array().ok_or(INVALID)? {
                let ip = string(addr, "HostIp")?;
                let host_port = string(addr, "HostPort")?
                    .parse::<u16>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("随机端口无法保证沿用，请先配置固定端口")?;
                rows.push(format!(
                    "{}:{} → {}",
                    if ip.is_empty() { "*" } else { ip },
                    host_port,
                    port
                ));
            }
        }
    }
    Ok(rows)
}

// 原样复制单网络设置，只移除由引擎动态分配的端点、地址和旧容器短 ID。
fn networking(v: &Value) -> Result<Value> {
    let h = &v["HostConfig"];
    let mode = string(h, "NetworkMode")?;
    let nets = v["Networks"].as_object().ok_or(INVALID)?;
    if nets.len() != 1
        || mode.starts_with("container:")
        || mode == "host"
        || ["PidMode", "IpcMode", "UTSMode"].iter().any(|k| {
            h[k].as_str()
                .is_some_and(|n| n.starts_with("container:") || n == "host")
        })
        || h["Privileged"] == true
        || ["VolumesFrom", "Links", "Devices", "DeviceRequests"]
            .iter()
            .any(|k| h[k].as_array().is_some_and(|a| !a.is_empty()))
    {
        return Err("多网络、特权、共享命名空间、关联容器或设备配置无法安全复制".into());
    }
    let (name, n) = nets.iter().next().ok_or(INVALID)?;
    if !n["IPAMConfig"].is_null()
        || n["Links"].as_array().is_some_and(|a| !a.is_empty())
        || v["Config"]["MacAddress"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    {
        return Err("静态网络地址或链接无法并存，请手动部署".into());
    }
    if matches!(mode, "none" | "bridge" | "default") {
        return Ok(json!({}));
    }
    let short = string(v, "Id")?.get(..12).ok_or(INVALID)?;
    let aliases: Vec<_> = n["Aliases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|alias| alias.as_str() != Some(short))
        .collect();
    Ok(
        json!({"EndpointsConfig":{name:{"Aliases":aliases,"DriverOpts":n["DriverOpts"],"GwPriority":n["GwPriority"]}}}),
    )
}

fn bindings(old: &Value, new_image: &Value) -> Result<()> {
    let host = &old["HostConfig"];
    let mounts = old["Mounts"].as_array().ok_or(INVALID)?;
    for m in mounts {
        let dst = string(m, "Destination")?;
        let src = match string(m, "Type")? {
            "volume" => string(m, "Name")?,
            "bind" => string(m, "Source")?,
            "tmpfs" => continue,
            _ => return Err("不支持复制该挂载类型".into()),
        };
        let explicit = host["Mounts"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| x["Source"] == src && x["Target"] == dst)
            || host["Binds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|x| {
                    x.strip_prefix(src)
                        .and_then(|s| s.strip_prefix(':'))
                        .is_some_and(|s| s.split(':').next() == Some(dst))
                });
        if !explicit {
            return Err("检测到匿名卷或无法核实的挂载，请先明确指定卷名".into());
        }
    }
    if new_image["Volumes"].as_object().is_some_and(|vols| {
        vols.keys()
            .any(|k| !mounts.iter().any(|m| m["Destination"] == *k))
    }) {
        return Err("新镜像将创建额外匿名卷，无法按原配置更新".into());
    }
    Ok(())
}

struct Plan {
    current: Value,
    previous: Option<Value>,
    summary: Value,
    revision: String,
    image: String,
}
pub(super) fn fingerprint(data: Value) -> String {
    format!(
        "{:?}",
        ring::digest::digest(&ring::digest::SHA256, data.to_string().as_bytes())
    )
}
fn snapshot(v: &Value) -> Value {
    json!([
        v["Id"],
        v["Name"],
        v["Image"],
        v["State"],
        v["Config"],
        v["HostConfig"],
        v["Mounts"],
        v["Networks"]
    ])
}
fn reference(v: &Value) -> Result<&str> {
    let image = labels(v)[REFERENCE]
        .as_str()
        .unwrap_or(string(&v["Config"], "Image")?);
    resources::image(image)
}
fn describe(v: &Value) -> Result<Value> {
    let h = &v["HostConfig"];
    Ok(
        json!({"name":cname(v)?,"id":v["Id"],"image":reference(v)?,"digest":v["Image"],
        "network":string(h,"NetworkMode")?,"restart":restart(v)?,"ports":ports(h)?,
        "mounts":v["Mounts"].as_array().ok_or(INVALID)?.len(),"variables":env(&v["Config"])?.len(),
        "health":has_health(&v["Config"]),"status":state(v)?}),
    )
}
fn has_health(config: &Value) -> bool {
    config["Healthcheck"]["Test"][0]
        .as_str()
        .is_some_and(|s| s != "NONE")
}
async fn inspect_image(e: &Engine, image: &str) -> Result<Value> {
    let out = e
        .run(&["image", "inspect", "--format", "{{json .}}", image], &[])
        .await
        .map_err(|_| "目标镜像不可用，请先拉取或检查镜像名")?;
    let data: Value = serde_json::from_slice(&out.out).map_err(|_| INVALID)?;
    digest(string(&data, "Id")?)?;
    let config = &data["Config"];
    if !config.is_object() || data["Os"] != "linux" {
        return Err("仅支持可读取配置的 Linux 镜像".into());
    }
    if ["com.docker.compose.project", "com.docker.swarm.service.id"]
        .iter()
        .any(|k| !config["Labels"][k].is_null())
    {
        return Err(INVALID.into());
    }
    Ok(data)
}
async fn plan(e: &Engine, id: &str, image: &str, rollback: bool) -> Result<Plan> {
    let old = inspect(e, id).await?;
    let now = describe(&old)?;
    let (previous, next, image) = if rollback {
        if !matches!(state(&old)?, "running" | "exited" | "created") {
            return Err("请等待当前容器状态稳定".into());
        }
        let l = labels(&old);
        let prev = l[PREVIOUS]
            .as_str()
            .ok_or("没有可核实的上一版本。仅支持本功能更新后保留的容器")?;
        check_id(prev)?;
        let backup = inspect(e, prev).await?;
        if prev == id
            || l[ORIGINAL] != cname(&old)?
            || l[BACKUP] != cname(&backup)?
            || state(&backup)? != "exited"
            || !cname(&backup)?.starts_with(&format!("{}-old-", cname(&old)?))
        {
            return Err("旧容器状态或名称已变化，不能自动回滚".into());
        }
        networking(&backup)?;
        bindings(&backup, &Value::Null)?;
        let mut next = describe(&backup)?;
        if l[RESTART] == "always" && restart(&backup)? == "no" {
            next["restart"] = json!("always");
        } else if next["restart"] != l[RESTART] {
            return Err("旧容器的重启策略已变化，请手动核对".into());
        }
        (Some(backup), next, String::new())
    } else {
        if state(&old)? != "running" {
            return Err("请选择运行中的独立容器".into());
        }
        if cname(&old)?.len() > 110 {
            return Err("容器名过长，请为保留版本留出命名空间".into());
        }
        networking(&old)?;
        let image = resources::image(image)?;
        let data = inspect_image(e, image).await?;
        let pinned = string(&data, "Id")?;
        let config = &data["Config"];
        bindings(&old, config)?;
        let mut next = now.clone();
        next["id"] = Value::Null;
        next["image"] = json!(image);
        next["digest"] = json!(pinned);
        let mut vars = env(config)?;
        vars.extend(env(&old["Config"])?);
        next["variables"] = json!(vars.len());
        if old["Config"]["Healthcheck"].is_null() {
            next["health"] = json!(has_health(config));
        }
        (None, next, image.into())
    };
    let summary = json!({"current":now,"next":next,"rollback":rollback});
    let revision = fingerprint(json!([
        snapshot(&old),
        previous.as_ref().map(snapshot),
        summary
    ]));
    Ok(Plan {
        current: old,
        previous,
        summary,
        revision,
        image,
    })
}

// 校验计划后才落库。写回记录失败不应误报引擎失败，也不能自动重试切换。
async fn recorded(
    record: Option<crate::ops::repository::releases::Record<'_>>,
    operation: impl std::future::Future<Output = Result<Value>>,
) -> Result<Value> {
    let mut result = operation.await;
    if let Some(record) = record {
        if record.finish(&result).is_err() {
            match &mut result {
                Ok(v) => v["historyWarning"] = json!(true),
                Err(e) => e.push_str("。本机发布记录未能更新，请重新核对容器状态"),
            }
        }
    }
    result
}
pub(super) async fn run(
    e: &Engine,
    action: &str,
    id: &str,
    o: &Options,
    journal: Option<&Journal<'_>>,
) -> Result<Value> {
    let rollback = matches!(action, "rollbackPreview" | "rollback");
    let plan = plan(e, id, &o.image, rollback).await?;
    if matches!(action, "updatePreview" | "rollbackPreview") {
        let mut summary = plan.summary;
        summary["revision"] = json!(plan.revision);
        return Ok(summary);
    }
    if o.revision != plan.revision
        || o.name != cname(&plan.current)?
        || o.ids.len() != if rollback { 2 } else { 1 }
        || (rollback && (plan.summary["next"]["id"] != o.ids[1] || !o.image.is_empty()))
        || plan.summary["next"]["digest"] != format!("sha256:{}", o.ids[0])
    {
        return Err(STALE.into());
    }
    let record = journal.map(|j| j.begin(&plan.summary)).transpose()?;
    recorded(record, switch::apply(e, plan)).await
}
