//! 文件选择和预览凭证均留在本地，WebView 不能传入路径或可执行命令。
mod native;
use crate::{adapters, model::Profile, service::Service};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{ipc::Channel, State};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::oneshot,
};
use uuid::Uuid;
type Result<T> = std::result::Result<T, String>;
const INVALID: &str = "备份请求无效";
const STALE: &str = "文件预览已失效或连接已变更，请重新预览";
const CANCEL: &str = "已取消";
const FAILED: &str = "备份进程中断，请检查可用空间和记录大小";
#[derive(Default)]
pub struct Jobs {
    active: Mutex<Option<(String, Option<oneshot::Sender<()>>)>>,
    plan: Mutex<Option<Plan>>,
}
struct Plan {
    token: String,
    at: Instant,
    id: String,
    profile: Value,
    path: PathBuf,
    digest: String,
    format: Option<String>,
    summary: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    action: String,
    id: String,
    job: String,
    #[serde(default)]
    passphrase: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    tables: Vec<String>,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    remote: bool,
}
struct Output {
    temp: PathBuf,
    destination: PathBuf,
}
impl Output {
    fn new(destination: PathBuf) -> Result<Self> {
        if destination.exists() {
            return Err("文件已存在，请另选新文件名".into());
        }
        let temp = destination.with_file_name(format!(".{}.part", Uuid::new_v4()));
        Ok(Self { temp, destination })
    }
    async fn pick(ext: &str) -> Result<Self> {
        let file = rfd::AsyncFileDialog::new()
            .set_file_name(format!("opshub-{}.{ext}", crate::bin_store::now()))
            .add_filter("OpsHub", &[ext])
            .save_file()
            .await
            .ok_or(CANCEL)?;
        Self::new(file.path().to_owned())
    }
    fn publish(&self) -> Result<()> {
        // 同目录原子创建，避免选择文件后目标被替换。
        std::fs::hard_link(&self.temp, &self.destination)
            .map_err(|_| "无法保存，请选择支持硬链接的本地目录和未使用的文件名".into())
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temp);
    }
}

#[tauri::command]
pub fn cancel_database_backup(job: String, jobs: State<Jobs>) {
    if let Some((id, cancel)) = jobs.active.lock().unwrap().as_mut() {
        if job == *id {
            if let Some(tx) = cancel.take() {
                let _ = tx.send(());
            }
        }
    }
}

#[tauri::command]
pub async fn database_backup(
    request: Request,
    progress: Channel<Value>,
    jobs: State<'_, Jobs>,
    service: State<'_, Service>,
) -> Result<Value> {
    let action = request.action.as_str();
    if !matches!(
        action,
        "list" | "backup" | "preview" | "restore" | "native" | "inspect" | "extract"
    ) || (action != "list" && !(8..=256).contains(&request.passphrase.chars().count()))
        || (action == "backup" && !matches!(request.mode.as_str(), "data" | "schema" | "both"))
        || (request.remote && action != "native")
        || request.job.is_empty()
    {
        return Err(INVALID.into());
    }
    let id = Uuid::parse_str(crate::scope::root(&request.id)).map_err(|_| INVALID)?;
    let (tx, rx) = oneshot::channel();
    {
        let mut slot = jobs.active.lock().unwrap();
        if slot.is_some() {
            return Err("已有备份或恢复任务正在执行".into());
        }
        *slot = Some((request.job.clone(), Some(tx)));
    }
    let interrupted = |reason: &str| {
        if action == "restore" {
            format!("{reason}，请核对目标库，已提交的操作不会自动撤销")
        } else {
            reason.to_owned()
        }
    };
    let result = tokio::select! {
        _=rx=>Err(interrupted(CANCEL)),
        _=tokio::time::sleep(Duration::from_secs(if action=="list"{60}else{14400}))=>Err(interrupted("任务超时")),
        result=run(&service,&jobs,&request,progress)=>result,
    };
    *jobs.active.lock().unwrap() = None;
    crate::audit(&format!("database_{action}"), id, result.is_ok());
    result
}

async fn confirm(message: String) -> Result<()> {
    if rfd::AsyncMessageDialog::new()
        .set_title("OpsHub · 请确认目标")
        .set_description(message)
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show()
        .await
        != rfd::MessageDialogResult::Ok
    {
        return Err(CANCEL.into());
    }
    Ok(())
}

async fn run(
    service: &Service,
    jobs: &Jobs,
    r: &Request,
    progress: Channel<Value>,
) -> Result<Value> {
    let action = r.action.as_str();
    let (p, password) = {
        let _credentials = service.credentials.lock().unwrap();
        service.endpoint(&r.id)?
    };
    let mut payload =
        json!({"action":action,"passphrase":r.passphrase,"tables":r.tables,"mode":r.mode});
    let mut output = None;
    let mut path = PathBuf::new();
    let mut plan = jobs.plan.lock().unwrap().take();
    if matches!(action, "restore" | "extract") {
        let prev = plan.take().ok_or(STALE)?;
        if prev.id != r.id
            || prev.profile != json!(p)
            || prev.token != r.token
            || prev.at.elapsed() > Duration::from_secs(300)
            || (action == "extract") != prev.format.is_some()
        {
            return Err(STALE.into());
        }
        path = prev.path;
        payload["digest"] = json!(prev.digest);
        if let Some(ext) = prev.format {
            confirm("解密后会生成含原始数据的明文文件。请妥善保管，不会自动执行文件。".into())
                .await?;
            output = Some(Output::pick(&ext).await?);
        } else {
            if password.is_empty() || password != r.password {
                return Err("目标数据库密码验证失败，请重新预览".into());
            }
            confirm(format!("恢复到 {} / {} （{}）\n{}\n请确认目标。操作可能新建表或写入空表，不会自动删除已建对象。",p.name,p.database,p.env,prev.summary)).await?;
        }
    } else if matches!(action, "preview" | "inspect") {
        let ext = if action == "preview" {
            "opsbak"
        } else {
            "opsnative"
        };
        path = rfd::AsyncFileDialog::new()
            .add_filter("OpsHub", &[ext])
            .pick_file()
            .await
            .ok_or(CANCEL)?
            .path()
            .to_owned();
        if !path.is_file() {
            return Err(INVALID.into());
        }
    } else if action != "list" {
        if r.remote {
            let route = p.tunnel.as_ref().ok_or("请先配置并验证 SSH 隧道")?;
            confirm(format!(
                "使用已验证的 SSH 主机 {} 上的官方工具导出 {} / {}？仅使用远端已有数据库认证。",
                route.host, p.name, p.database
            ))
            .await?;
        }
        output = Some(
            Output::pick(if action == "backup" {
                "opsbak"
            } else {
                "opsnative"
            })
            .await?,
        );
    }
    if let Some(out) = &output {
        if action == "extract" {
            payload["output"] = json!(out.temp)
        } else {
            path = out.temp.clone()
        }
    }
    payload["path"] = json!(path);
    let _guard = if action == "restore" {
        Some(
            service
                .bin
                .lock
                .try_lock()
                .map_err(|_| "另一个写入正在进行")?,
        )
    } else {
        None
    };
    if json!(service.db.scoped(&r.id)?.0) != json!(p) {
        return Err(STALE.into());
    }
    let _drivers = service.drivers.access.read().await;
    let (mut target, _lease) = if r.remote || matches!(action, "extract" | "inspect") {
        (p.clone(), None)
    } else {
        service.route(&p).await?
    };
    let jdbc = !matches!(action, "native" | "extract" | "inspect");
    if jdbc || action == "native" {
        target.port = target.resolved_port().await?;
        target.bastion = None;
    }
    let driver = if jdbc {
        let driver = service.resolve_driver(&p)?;
        payload["driverClass"] = json!(driver.class.unwrap_or_default());
        payload["profile"] = json!(target);
        payload["password"] = json!(password);
        Some(driver.file)
    } else {
        None
    };
    payload["format"] = json!(if p.kind == "mysql" { "sql" } else { "dump" });
    let mut child = adapters::java(&service.root, driver.as_deref(), "dev.datahub.jdbc.Backup")?
        .spawn()
        .map_err(|_| "未能启动内置 Java 服务")?;
    let mut input = child.stdin.take().ok_or(FAILED)?;
    input
        .write_all(format!("{payload}\n").as_bytes())
        .await
        .map_err(|_| FAILED)?;
    if action == "native" {
        native::dump(service, &target, &password, r.remote, &mut input).await?;
    }
    drop(input);
    let mut lines = BufReader::new(child.stdout.take().ok_or(FAILED)?).lines();
    let mut result = None;
    while let Some(line) = lines.next_line().await.map_err(|_| FAILED)? {
        let mut event: Value = serde_json::from_str(&line).map_err(|_| FAILED)?;
        if let Some(reason) = event["error"].as_str() {
            return Err(reason.to_string());
        }
        if event["result"].is_object() {
            result = Some(event["result"].take());
        } else {
            let _ = progress.send(event);
        }
    }
    if !child.wait().await.map_err(|_| FAILED)?.success() {
        return Err(FAILED.into());
    }
    let mut result = result.ok_or(FAILED)?;
    if matches!(action, "preview" | "inspect") {
        let token = Uuid::new_v4().to_string();
        let digest = result["digest"].as_str().ok_or(FAILED)?.to_owned();
        let format = result["format"].as_str().map(String::from);
        let summary = format!(
            "{} 张表，共 {} 行",
            result["tables"].as_array().map_or(0, Vec::len),
            result["rows"]
        );
        *jobs.plan.lock().unwrap() = Some(Plan {
            token: token.clone(),
            at: Instant::now(),
            id: r.id.clone(),
            profile: json!(p),
            path,
            digest,
            format,
            summary,
        });
        result["token"] = json!(token);
    }
    result.as_object_mut().ok_or(FAILED)?.remove("digest");
    if let Some(out) = output {
        out.publish()?
    }
    Ok(result)
}

#[cfg(test)]
pub(crate) async fn check_tunnel_catalog(service: &Service, p: &Profile, secret: &str) {
    let id = service.db.insert_project(p, None, "builtin:demo").unwrap();
    service
        .sessions
        .lock()
        .unwrap()
        .insert(id.clone(), secret.into());
    let request = serde_json::from_value(json!({"id":id,"action":"list","job":"fixture"})).unwrap();
    let reply = run(
        service,
        &Jobs::default(),
        &request,
        Channel::new(|_| Ok(())),
    )
    .await
    .unwrap();
    assert!(reply["tables"].is_array());
    #[cfg(unix)]
    {
        // 本机 SSH fixture 只回复固定字节，不执行传入的命令。
        use std::process::Stdio;
        let mut echo = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        native::dump(service, p, secret, true, &mut echo.stdin.take().unwrap())
            .await
            .unwrap();
        let result = echo.wait_with_output().await.unwrap();
        assert_eq!(result.stdout, b"fixture-ok\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publish_never_overwrites_a_racing_file() {
        let path = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let output = Output::new(path.clone()).unwrap();
        let temp = output.temp.clone();
        std::fs::write(&temp, b"new").unwrap();
        std::fs::write(&path, b"old").unwrap();
        assert!(output.publish().is_err());
        drop(output);
        assert!(!temp.exists());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert!(Output::new(path.clone()).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
