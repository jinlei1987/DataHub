//! 服务操作仅接受单个普通单元名，禁用交互式提权和分页器。
use super::{managed::Links, tools::execute, uuid, Result};
use serde_json::{json, Value};
use tauri::State;
const SERVICES: &str = r#"export LC_ALL=C SYSTEMD_COLORS=0
systemctl --no-pager --plain --no-legend list-units --all --type=service || exit 1
echo '=files='
systemctl --no-pager --plain --no-legend list-unit-files --type=service || exit 1"#;
fn validate_unit(unit: &str) -> Result<()> {
    if unit.len() > 255
        || unit.len() <= 8
        || !unit.ends_with(".service")
        || unit.starts_with(['-', '.'])
        || !unit
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"._-@:".contains(&v))
    {
        return Err("仅支持单个标准服务名称".into());
    }
    Ok(())
}
fn command(action: &str, unit: &str) -> Result<(&'static str, String)> {
    let verb = match action {
        "start" => "启动",
        "stop" => "停止",
        "restart" => "重启",
        "enable" => "启用开机自启",
        "disable" => "关闭开机自启",
        _ => return Err("无效服务操作".into()),
    };
    validate_unit(unit)?;
    Ok((
        verb,
        format!("systemctl --no-ask-password --no-pager {action} -- {unit}"),
    ))
}
fn process_command(action: &str, key: &str) -> Result<String> {
    if !matches!(
        action,
        "processes" | "identify" | "processPorts" | "terminate"
    ) {
        return Err("无效进程操作".into());
    }
    if action != "processes" {
        let parts: Vec<_> = key.split(':').collect();
        if parts.len() != 3
            || parts.iter().any(|x| x.parse::<u64>().is_err())
            || parts[0].parse::<u32>().unwrap_or(0) < if action == "terminate" { 2 } else { 1 }
        {
            return Err("进程标识无效".into());
        }
    }
    Ok(format!(
        "python3 -I -c {} {} {}",
        super::engine::quote(include_str!("processes.py")),
        action,
        super::engine::quote(key)
    ))
}
async fn process(links: &Links, session: &str, action: &str, key: &str) -> Result<Value> {
    let live = links.get(session)?;
    let cmd = process_command(action, key)?;
    let a = &live.asset;
    let changed = "进程已变化、权限不足或无法访问 Linux /proc，请刷新";
    if action == "terminate" {
        let name = execute(&live.client, &process_command("identify", key)?, 8).await?;
        if name["code"] != 0 {
            return Err(changed.into());
        }
        let name: String = serde_json::from_str(name["output"].as_str().ok_or(changed)?.trim())
            .map_err(|_| changed)?;
        let dialog = rfd::AsyncMessageDialog::new()
            .set_title("再次确认结束进程")
            .set_description(format!(
                "{} · {}@{}:{} · {}\n{} · PID:启动标识 {}\n发送 SIGTERM，可能中断业务。",
                a.name,
                a.user,
                a.host,
                a.port,
                a.env,
                name.escape_default(),
                key
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            .await;
        if dialog != rfd::MessageDialogResult::Ok {
            return Err("已取消".into());
        }
        if !std::sync::Arc::ptr_eq(&live, &links.get(session)?) {
            return Err("会话已变化".into());
        }
    }
    let result = execute(&live.client, &cmd, 15).await;
    if action == "terminate" {
        crate::audit(
            &format!("ssh_terminate process={key}"),
            uuid(&a.id)?,
            result.as_ref().is_ok_and(|v| v["code"] == 0),
        );
    }
    let result = result?;
    if result["code"] != 0 {
        return Err(if action == "processes" {
            "读取进程需要 Linux /proc 和 Python 3.6+"
        } else if result["code"] == 3 {
            "当前主机不支持 pidfd，请检查 Linux 内核和 Python 3.9+"
        } else {
            changed
        }
        .into());
    }
    if action == "terminate" {
        return Ok(json!({"sent":true}));
    }
    let out = result["output"].as_str().ok_or(changed)?;
    if action == "processPorts" {
        return serde_json::from_str(out).map_err(|_| changed.into());
    }
    let rows = out
        .split_terminator('\n')
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect::<Vec<_>>();
    Ok(json!({"rows":rows,"truncated":result["truncated"]}))
}
#[test]
fn validate_process() {
    for input in ["1:23:4", "0:1:2", "2", "-1:1:2", "3:2:4;exit", "2::1"] {
        assert!(process_command("terminate", input).is_err())
    }
    assert!(process_command("terminate", "12:12345:67890").is_ok());
}

#[tauri::command]
pub async fn ssh_host(
    links: State<'_, Links>,
    session: String,
    action: String,
    unit: String,
) -> Result<Value> {
    if matches!(action.as_str(), "processes" | "terminate" | "processPorts") {
        return process(&links, &session, &action, &unit).await;
    }
    let live = links.get(&session)?;
    let id = uuid(&live.asset.id)?;
    if action == "journal" {
        validate_unit(&unit)?;
        let cmd = format!("journalctl --no-pager -n 200 -o short-iso --unit={unit}");
        let data = execute(&live.client, &cmd, 12).await?;
        if data["code"] != 0 {
            return Err("无法读取系统日志，请检查账号权限".into());
        }
        return Ok(data);
    }
    if action == "processUnit" {
        let pid = unit
            .parse::<u32>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or("无效 PID")?;
        let cmd = format!("cat /proc/{pid}/comm && cat /proc/{pid}/cgroup");
        let data = execute(&live.client, &cmd, 8).await?;
        if data["code"] != 0 {
            return Err("进程已退出或无权限".into());
        }
        let mut lines = data["output"].as_str().unwrap_or_default().lines();
        let name = lines.next().unwrap_or_default();
        let service = lines
            .flat_map(|line| line.split('/'))
            .find(|v| validate_unit(v).is_ok())
            .unwrap_or_default();
        return Ok(json!({"name":name,"service":service}));
    }
    if matches!(action.as_str(), "services" | "ports") {
        let cmd = if action == "services" {
            SERVICES
        } else {
            "LC_ALL=C ss -H -lntup"
        };
        let data = execute(&live.client, cmd, 12).await?;
        if data["code"] != 0 {
            return Err(if action == "services" {
                "无法读取 systemd，请检查系统及权限"
            } else {
                "无法读取监听端口，请检查 ss 及权限"
            }
            .into());
        }
        return Ok(data);
    }
    let (verb, cmd) = command(&action, &unit)?;
    let a = &live.asset;
    let dialog = rfd::AsyncMessageDialog::new()
        .set_title("再次确认服务操作")
        .set_description(format!(
            "{} · {}\n{}@{}:{}\n{} {}\n可能中断业务或影响下次启动。",
            a.name, a.env, a.user, a.host, a.port, verb, unit
        ))
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            verb.into(),
            "取消".into(),
        ))
        .show()
        .await;
    if !matches!(dialog,rfd::MessageDialogResult::Custom(ref s) if s==verb)
        && dialog != rfd::MessageDialogResult::Ok
    {
        return Err("已取消操作".into());
    }
    if !std::sync::Arc::ptr_eq(&live, &links.get(&session)?) {
        return Err("会话已变化".into());
    }
    let result = execute(&live.client, &cmd, 30).await;
    let success = result.as_ref().is_ok_and(|r| r["code"] == 0);
    crate::audit(&format!("ssh_service_{action} unit={unit}"), id, success);
    result?;
    if !success {
        return Err("systemd 未成功完成操作，请核对服务状态和当前账号权限".into());
    }
    Ok(json!({"code":0}))
}
#[test]
fn service_command_is_single_target() {
    assert!(command("restart", "app@worker.service").is_ok());
    for unit in [
        "-a.service",
        "x;id.service",
        "*.service",
        "a b.service",
        "a.socket",
        "../app.service",
    ] {
        assert!(command("start", unit).is_err())
    }
    assert!(command("kill", "app.service").is_err());
}
