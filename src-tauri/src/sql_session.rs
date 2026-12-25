//! 查询标签绑定独立 JDBC 进程。预览 SQL 留在进程内，前端只回传一次性令牌。
use crate::{adapters, ops::tunnel::Lease, service::Service};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::State;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdout},
};
use uuid::Uuid;
type Result<T> = std::result::Result<T, String>;
const CLOSED: &str = "会话中断，未提交的事务已结束。如正在提交，请核对数据库状态";
const STALE: &str = "事务或预览已失效，请核对数据库后重新操作";
#[derive(Default)]
pub struct Pool(Mutex<HashMap<Uuid, Option<Session>>>);
struct Session {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
    _lease: Option<Lease>,
    target: Value,
    id: String,
    manual: bool,
    stream: bool,
    used: Instant,
    ticket: Option<(String, String, Instant)>,
    changes: u64,
}
impl Pool {
    pub fn expire(&self) {
        self.0.lock().unwrap().retain(|_, s| {
            s.as_ref().is_none_or(|s| {
                s.used.elapsed() < Duration::from_secs(if s.manual { 600 } else { 300 })
            })
        });
    }
}
impl Session {
    async fn send(&mut self, action: &str, sql: &str) -> Result<Value> {
        let request = json!({"action":action,"sql":sql});
        self.child
            .stdin
            .as_mut()
            .ok_or(CLOSED)?
            .write_all(format!("{request}\n").as_bytes())
            .await
            .map_err(|_| CLOSED)?;
        let line = self
            .lines
            .next_line()
            .await
            .map_err(|_| CLOSED)?
            .ok_or(CLOSED)?;
        let mut answer: Value = serde_json::from_str(&line).map_err(|_| CLOSED)?;
        if let Some(err) = answer["error"].as_str() {
            return Err(err.into());
        }
        if action == "preview" {
            let token = Uuid::new_v4().to_string();
            let summary = format!(
                "{} {} · 预计 {} 行",
                answer["verb"].as_str().ok_or(CLOSED)?,
                answer["table"].as_str().ok_or(CLOSED)?,
                answer["rows"]
            );
            self.ticket = Some((token.clone(), summary, Instant::now()));
            answer["token"] = json!(token);
        }
        if action == "apply" {
            self.changes += answer["written"].as_u64().unwrap_or(0);
        }
        self.used = Instant::now();
        Ok(answer)
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    tab: String,
    #[serde(default)]
    manual: bool,
    #[serde(default, rename = "requestId")]
    request_id: String,
    id: String,
    action: String,
    #[serde(default)]
    sql: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    token: String,
}
async fn run(service: &Service, session: &mut Option<Session>, r: &Request) -> Result<Value> {
    let action = r.action.as_str();
    if action == "rollback" {
        if let Some(mut active) = session.take() {
            active.send("rollback", "").await?;
        }
        return Ok(json!({}));
    }
    let (p, secret) = {
        let _guard = service.credentials.lock().unwrap();
        service.endpoint(&r.id)?
    };
    // 手动事务过期后绝不能把下一次预览降级为自动提交。
    if r.manual != session.as_ref().is_some_and(|s| s.manual) {
        return Err(STALE.into());
    }
    if !matches!(p.kind.as_str(), "mysql" | "postgres") {
        return Err(STALE.into());
    }
    if session.is_none() {
        if !matches!(action, "begin" | "preview" | "stream") {
            return Err(STALE.into());
        }
        let _driver = service.drivers.access.read().await;
        let selected = service.resolve_driver(&p)?;
        let (mut target, lease) = service.route(&p).await?;
        target.port = target.resolved_port().await?;
        target.bastion = None;
        let manual = action == "begin";
        let stream = action == "stream";
        let init = json!({"stream":stream,"profile":target,"driverClass":selected.class,"password":secret,"manual":manual});
        let mut child = adapters::java(
            &service.root,
            Some(&selected.file),
            "dev.datahub.jdbc.SqlSession",
        )?
        .spawn()
        .map_err(|_| CLOSED)?;
        child
            .stdin
            .as_mut()
            .ok_or(CLOSED)?
            .write_all(format!("{init}\n").as_bytes())
            .await
            .map_err(|_| CLOSED)?;
        let lines = BufReader::new(child.stdout.take().ok_or(CLOSED)?).lines();
        *session = Some(Session {
            child,
            lines,
            _lease: lease,
            target: json!(p),
            id: r.id.clone(),
            manual,
            stream,
            used: Instant::now(),
            ticket: None,
            changes: 0,
        });
    }
    let s = session.as_mut().ok_or(STALE)?;
    if s.id != r.id || s.target != json!(p) || s.used.elapsed() > Duration::from_secs(600) {
        return Err(STALE.into());
    }
    if s.stream != matches!(action, "stream" | "next") && !(s.manual && action == "next")
        || action == "query" && !s.manual
    {
        return Err(STALE.into());
    }
    let mut guard = None;
    if matches!(action, "apply" | "commit") {
        let summary = if action == "apply" {
            let (token, summary, time) = s.ticket.take().ok_or(STALE)?;
            if token != r.token || time.elapsed() > Duration::from_secs(300) {
                return Err(STALE.into());
            }
            summary
        } else {
            if !s.manual || s.ticket.is_some() {
                return Err(STALE.into());
            }
            format!("提交本事务，共 {} 行修改", s.changes)
        };
        if secret.is_empty() || secret != r.password {
            return Err("连接密码错误，未提交的事务已回滚".into());
        }
        let approved = rfd::AsyncMessageDialog::new()
            .set_title("再次确认 SQL 操作")
            .set_description(format!(
                "{} / {} · {}\n{}\n直接 SQL 不进入回收站，请确认已备份。",
                p.name, p.database, p.env, summary
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show()
            .await;
        if approved != rfd::MessageDialogResult::Ok {
            return Err("已取消，未提交的事务已回滚".into());
        }
        guard = Some(service.bin.lock.lock().await);
        if json!(service.db.scoped(&r.id)?.0) != s.target {
            return Err(STALE.into());
        }
    }
    if action == "discard" {
        s.ticket = None;
    }
    let answer = s.send(action, &r.sql).await?;
    drop(guard);
    if action == "commit"
        || (!s.manual && action != "preview" && !(s.stream && answer["more"] == true))
    {
        *session = None;
    }
    Ok(answer)
}
#[tauri::command]
pub async fn sql_session(
    request: Request,
    pool: State<'_, Pool>,
    service: State<'_, Service>,
) -> Result<Value> {
    let key = Uuid::parse_str(&request.tab).map_err(|_| STALE)?;
    let id = Uuid::parse_str(crate::scope::root(&request.id)).map_err(|_| STALE)?;
    if !matches!(
        request.action.as_str(),
        "begin"
            | "preview"
            | "query"
            | "stream"
            | "next"
            | "apply"
            | "discard"
            | "rollback"
            | "commit"
    ) || request.sql.len() > 65536
    {
        return Err("无效操作或语句过长".into());
    }
    let mut session = {
        let mut all = pool.0.lock().unwrap();
        if all.len() >= 6 && !all.contains_key(&key) {
            return Err("同时最多打开 6 个事务或预览".into());
        }
        if all.get(&key).is_some_and(Option::is_none) {
            return Err("此标签正在执行操作".into());
        }
        all.insert(key, None).flatten()
    };
    let result = if matches!(
        request.action.as_str(),
        "query" | "preview" | "begin" | "stream" | "next"
    ) {
        let key = request.request_id.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let registered = {
            let mut tasks = service.running.lock().unwrap();
            if Uuid::parse_str(&key).is_err() || tasks.contains_key(&key) || tasks.len() >= 6 {
                false
            } else {
                tasks.insert(key.clone(), tx);
                true
            }
        };
        if !registered {
            Err("查询繁忙，事务已关闭".into())
        } else {
            let reply = tokio::select! {
             r=tokio::time::timeout(Duration::from_secs(60),run(&service,&mut session,&request))=>r.unwrap_or_else(|_|Err(CLOSED.into())),
             _=rx=>Err("已取消，手动事务同时回滚".into()),
            };
            service.running.lock().unwrap().remove(&key);
            reply
        }
    } else {
        tokio::time::timeout(
            Duration::from_secs(120),
            run(&service, &mut session, &request),
        )
        .await
        .unwrap_or_else(|_| Err(CLOSED.into()))
    };
    let mut all = pool.0.lock().unwrap();
    if result.is_ok() && session.is_some() {
        all.insert(key, session);
    } else {
        all.remove(&key);
    }
    crate::audit(&format!("sql_{}", request.action), id, result.is_ok());
    result
}
