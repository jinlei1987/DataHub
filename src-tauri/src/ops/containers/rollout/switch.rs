use super::*;
use tokio::time::{sleep, Duration, Instant};

fn config(plan: &Plan, backup: &str) -> Result<Value> {
    let old = &plan.current;
    let mut c = old["Config"].clone();
    let id = string(old, "Id")?;
    c["Image"] = plan.summary["next"]["digest"].clone();
    if c["Hostname"] == id[..12] {
        c["Hostname"] = json!("");
    }
    let l = &mut c["Labels"];
    if l.is_null() {
        *l = json!({});
    }
    if !l.is_object() {
        return Err(INVALID.into());
    }
    l[PREVIOUS] = json!(id);
    l[BACKUP] = json!(backup);
    l[ORIGINAL] = json!(cname(old)?);
    l[RESTART] = json!(restart(old)?);
    l[REFERENCE] = json!(plan.image);
    c["HostConfig"] = old["HostConfig"].clone();
    c["NetworkingConfig"] = networking(old)?;
    Ok(c)
}

fn verify(plan: &Plan, expected: &Value, new: &Value) -> Result<()> {
    let c = &new["Config"];
    let auto_host = string(new, "Id")?.get(..12).ok_or(INVALID)?;
    // Docker 的未指定 OomKillDisable 和显式 false 都允许 OOM kill。
    let normalized = |mut host: Value| {
        if host["OomKillDisable"].is_null() {
            host["OomKillDisable"] = json!(false);
        }
        host
    };
    let actual = env(c)?;
    let target = &plan.summary["next"];
    if new["Image"] != target["digest"]
        || state(new)? != "created"
        || normalized(expected["HostConfig"].clone()) != normalized(new["HostConfig"].clone())
        || target["variables"] != actual.len()
        || target["health"] != has_health(c)
        || env(expected)?
            .iter()
            .any(|(key, value)| actual.get(key) != Some(value))
        || expected["Labels"]
            .as_object()
            .ok_or(INVALID)?
            .iter()
            .any(|(k, v)| &c["Labels"][k] != v)
        || expected
            .as_object()
            .ok_or(INVALID)?
            .iter()
            .any(|(k, v)| match k.as_str() {
                "HostConfig" | "NetworkingConfig" | "Labels" | "Env" => false,
                "Hostname" if v == "" => c[k] != auto_host,
                "Healthcheck" if v.is_null() => false,
                _ => &c[k] != v,
            })
    {
        return Err(INVALID.into());
    }
    if new["Mounts"] != plan.current["Mounts"] || networking(new)? != expected["NetworkingConfig"] {
        return Err(INVALID.into());
    }
    Ok(())
}

// 没有 HEALTHCHECK 时只确认进程连续运行，不能据此判断应用是否可用。
pub(super) async fn healthy(e: &Engine, id: &str, expected_health: bool) -> Result<()> {
    let start = Instant::now();
    let mut first = None;
    let mut observed = None;
    const FORMAT: &str = r#"{{.State.Status}} {{.State.StartedAt}} {{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}"#;
    while start.elapsed() < Duration::from_secs(60) {
        let out = e
            .run(&["container", "inspect", "--format", FORMAT, id], &[])
            .await?;
        let mut parts = std::str::from_utf8(&out.out)
            .map_err(|_| INVALID)?
            .split_whitespace();
        let (Some("running"), Some(at), health) = (parts.next(), parts.next(), parts.next()) else {
            return Err("容器未保持运行".into());
        };
        if first.get_or_insert_with(|| at.to_owned()) != at {
            return Err("容器未保持运行".into());
        }
        if expected_health && health == Some("none") {
            return Err("容器健康检查失败".into());
        }
        match health {
            Some("healthy") => return Ok(()),
            Some("none")
                if observed.get_or_insert_with(Instant::now).elapsed()
                    >= Duration::from_secs(3) =>
            {
                return Ok(())
            }
            Some("none" | "starting") => sleep(Duration::from_millis(750)).await,
            _ => return Err("容器健康检查失败".into()),
        }
    }
    Err("健康检查等待超过 60 秒".into())
}

async fn policy(e: &Engine, id: &str, to: &str) -> Result<()> {
    e.run(&["update", &format!("--restart={to}"), id], &[])
        .await?;
    Ok(())
}

struct Change<'a> {
    out: &'a Value,
    incoming: &'a Value,
    original: &'a str,
    backup: &'a str,
    restore_always: bool,
}
impl Change<'_> {
    async fn swap(&self, e: &Engine) -> Result<()> {
        let a = string(self.out, "Id")?;
        let b = string(self.incoming, "Id")?;
        if state(self.out)? == "running" {
            e.run(&["stop", a], &[]).await?;
        }
        // 防止引擎重启后保留版本与新版本同时写入同一数据卷。
        if restart(self.out)? == "always" {
            policy(e, a, "no").await?;
        }
        e.run(&["rename", a, self.backup], &[]).await?;
        e.run(&["rename", b, self.original], &[]).await?;
        if self.restore_always {
            policy(e, b, "always").await?;
        }
        e.run(&["start", b], &[]).await?;
        healthy(e, b, has_health(&self.incoming["Config"])).await
    }

    // 只对这次切换涉及的两个完整 ID 补偿。未知状态、外部改名或失联时不猜测。
    async fn recover(&self, e: &Engine) -> Result<()> {
        let a = string(self.out, "Id")?;
        let b = string(self.incoming, "Id")?;
        let current = inspect(e, a).await?;
        let candidate = inspect(e, b).await?;
        let origin = cname(self.incoming)?;
        if ![self.original, self.backup].contains(&cname(&current)?)
            || ![self.original, origin].contains(&cname(&candidate)?)
            || !matches!(state(&current)?, "exited" | "created" | "running")
        {
            return Err(STALE.into());
        }
        match state(&candidate)? {
            "running" | "restarting" if cname(&candidate)? == self.original => {
                e.run(&["stop", b], &[]).await?;
            }
            "created" | "exited" => (),
            _ => return Err(STALE.into()),
        }
        if restart(&candidate)? == "always" {
            policy(e, b, "no").await?;
        }
        if cname(&candidate)? != origin {
            e.run(&["rename", b, origin], &[]).await?;
        }
        if cname(&current)? != self.original {
            e.run(&["rename", a, self.original], &[]).await?;
        }
        if restart(self.out)? == "always" && restart(&current)? == "no" {
            policy(e, a, "always").await?;
        }
        if state(self.out)? == "running" {
            if state(&current)? == "exited" {
                e.run(&["start", a], &[]).await?;
            }
            healthy(e, a, has_health(&self.out["Config"])).await?;
        }
        Ok(())
    }
}

pub(super) async fn apply(e: &Engine, plan: Plan) -> Result<Value> {
    let original = cname(&plan.current)?;
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let rollback = plan.previous.is_some();
    let backup = format!(
        "{}-{}-{}",
        original,
        if rollback { "replaced" } else { "old" },
        &suffix[..8]
    );
    resources::name(&backup)?;
    let incoming = if let Some(previous) = &plan.previous {
        previous.clone()
    } else {
        let temp = format!("opshub-new-{suffix}");
        let cfg = config(&plan, &backup)?;
        let id = create::candidate(e, &temp, &cfg).await?;
        let new = inspect(e, &id)
            .await
            .map_err(|_| format!("请核对候选容器 {temp}，原服务未停"))?;
        if cname(&new)? != temp || verify(&plan, &cfg, &new).is_err() {
            return Err(format!(
                "候选容器 {temp} 配置不一致，已停止切换，原服务未停"
            ));
        }
        new
    };
    let a = string(&plan.current, "Id")?;
    let b = string(&incoming, "Id")?;
    if snapshot(&inspect(e, b).await?) != snapshot(&incoming)
        || snapshot(&inspect(e, a).await?) != snapshot(&plan.current)
    {
        return Err(STALE.into());
    }
    let change = Change {
        out: &plan.current,
        incoming: &incoming,
        original,
        backup: &backup,
        restore_always: rollback
            && plan.summary["next"]["restart"] == "always"
            && restart(&incoming)? == "no",
    };
    if let Err(reason) = change.swap(e).await {
        let reason = match reason.as_str() {
            "容器健康检查失败" | "容器未保持运行" | "健康检查等待超过 60 秒" => {
                reason.as_str()
            }
            _ => "切换未完成",
        };
        if change.recover(e).await.is_ok() {
            return Err(format!(
                "{reason}，已恢复原容器状态，目标版本保留为 {}",
                cname(&incoming)?
            ));
        }
        return Err(format!(
            "{reason}，无法确认恢复结果，请立即核对容器 {} 和 {}，不要重复提交",
            &a[..12],
            &b[..12]
        ));
    }
    Ok(json!({"created":b,"backup":backup}))
}
