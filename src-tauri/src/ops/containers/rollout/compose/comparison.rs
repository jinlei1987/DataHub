use super::*;

fn list(mut values: Vec<String>) -> String {
    values.sort();
    if values.is_empty() {
        "无".into()
    } else {
        values.join("、")
    }
}

fn port_map(s: &Value) -> String {
    list(
        s["ports"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                let host = p["host_ip"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("*");
                let port = p["published"].as_str().unwrap_or("动态");
                let protocol = p["protocol"].as_str().unwrap_or("tcp");
                format!("{host}:{port} → {}/{protocol}", p["target"])
            })
            .collect(),
    )
}

// 只比较 YAML 显式指定的变量。镜像默认值并非文件中缺失的变量。
// Compose 的 config 输出为再次解析转义了 $，比较前恢复字面量。
fn variables(s: &Value, old: &Value) -> Result<Value> {
    let live = env(&old["Config"])?;
    let mut count = 0;
    let mut different = 0;
    for (key, value) in s["environment"].as_object().into_iter().flatten() {
        count += 1;
        if live.get(key).map(String::as_str)
            != value.as_str().map(|v| v.replace("$$", "$")).as_deref()
        {
            different += 1;
        }
    }
    Ok(
        json!({"label":"环境变量（显式声明）","actual":format!("{} 项一致",count-different),"desired":format!("{count} 项声明，{different} 项不同"),"changed":different>0}),
    )
}
fn row(label: &str, actual: String, desired: String) -> Value {
    json!({"label":label,"changed":actual!=desired,"actual":actual,"desired":desired})
}
pub(super) async fn compare(e: &Engine, o: &Options, old: &Value) -> Result<Value> {
    validate(old, o)?;
    if member(e, o).await? != old["Id"] {
        return Err(STALE.into());
    }
    let model = model::read(e, o).await?;
    let s = &model["services"][&o.service];
    if !s.is_object() {
        return Err(CHANGED.into());
    }
    let l = labels(old);
    let image = l[TAG].as_str().unwrap_or(string(&old["Config"], "Image")?);
    let desired = s["image"].as_str().unwrap_or("未指定");
    let actual_mounts = old["Mounts"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .map(|m| {
            format!(
                "{} · {}",
                m["Destination"].as_str().unwrap_or("—"),
                if m["RW"] == true { "读写" } else { "只读" }
            )
        })
        .collect();
    let mounts = s["volumes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            format!(
                "{} · {}",
                m["target"].as_str().unwrap_or("—"),
                if m["read_only"] == true {
                    "只读"
                } else {
                    "读写"
                }
            )
        })
        .collect();
    let networks = old["Networks"]
        .as_object()
        .ok_or(INVALID)?
        .keys()
        .cloned()
        .collect();
    let desired_networks = if let Some(mode) = s["network_mode"].as_str() {
        mode.to_string()
    } else {
        list(
            s["networks"]
                .as_object()
                .into_iter()
                .flat_map(|n| n.keys())
                .map(|k| {
                    model["networks"][k]["name"]
                        .as_str()
                        .unwrap_or(k)
                        .to_string()
                })
                .collect(),
        )
    };
    let rows = vec![
        row(
            "镜像引用",
            resources::image(image)?.into(),
            resources::image(desired).unwrap_or("未指定或需构建").into(),
        ),
        row("端口映射", list(ports(&old["HostConfig"])?), port_map(s)),
        row("网络", list(networks), desired_networks),
        row("挂载目标与权限", list(actual_mounts), list(mounts)),
        row(
            "重启策略",
            restart(old)?.trim_end_matches(":0").to_owned(),
            s["restart"]
                .as_str()
                .unwrap_or("no")
                .trim_end_matches(":0")
                .to_owned(),
        ),
        variables(s, old)?,
    ];
    let matches = model::matches(e, o, old, &model).await?;
    if snapshot(&inspect_container(e, string(old, "Id")?).await?) != snapshot(old) {
        return Err(STALE.into());
    }
    Ok(json!({"rows":rows,"matches":matches}))
}
