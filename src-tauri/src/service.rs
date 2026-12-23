use crate::{adapters, model::Profile, repository::Repository};
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf, sync::Mutex, time::Duration};
use tokio::sync::oneshot;

pub struct Service {
    pub transfer: tokio::sync::Mutex<Option<crate::transfer::Plan>>,
    pub bin: crate::recycle::Bin,
    pub root: PathBuf,
    pub db: Repository,
    pub sessions: Mutex<HashMap<String, String>>,
    pub running: Mutex<HashMap<String, oneshot::Sender<()>>>,
}
impl Service {
    pub async fn run(
        &self,
        p: &Profile,
        password: &str,
        action: &str,
        text: &str,
    ) -> Result<Value, String> {
        p.validate()?;
        if text.len() > 65536
            || password.len() > 4096
            || !matches!(action, "test" | "catalog" | "query")
        {
            return Err("请求无效或文本超出上限".into());
        }
        if action == "query" && p.env == "prod" && !matches!(p.kind.as_str(), "redis" | "mongo") {
            return Err("当前生产连接仅开放对象浏览，请用只读账号并等待查询权限配置".into());
        }
        tokio::time::timeout(Duration::from_secs(21), async {
            match p.kind.as_str() {
                "redis" => adapters::redis_request(p, password, action, text).await,
                "mongo" => adapters::mongo_request(p, password, action, text).await,
                _ => adapters::jdbc(&self.root, p, password, action, text).await,
            }
        })
        .await
        .map_err(|_| "请求超时，请检查数据库和网络")?
    }
    pub async fn execute(
        &self,
        id: &str,
        request_id: &str,
        action: &str,
        text: &str,
    ) -> Result<Value, String> {
        let (profile, remember) = self.db.get(id)?;
        let password = self.session_secret(id, remember)?;
        let (tx, rx) = oneshot::channel();
        {
            let mut tasks = self.running.lock().unwrap();
            if tasks.contains_key(request_id) || tasks.len() >= 6 {
                return Err("已有查询运行，请稍后再试".into());
            }
            tasks.insert(request_id.into(), tx);
        }
        let outcome = tokio::select! { res=self.run(&profile,&password,action,text)=>res,_=rx=>Err("已取消查询".into()) };
        self.running.lock().unwrap().remove(request_id);
        eprintln!(
            "[{}] request={} connection={} kind={} action={} success={}",
            if outcome.is_ok() { "info" } else { "warn" },
            request_id,
            id,
            profile.kind,
            action,
            outcome.is_ok()
        );
        outcome
    }
}

impl Service {
    pub fn session_secret(&self, id: &str, remember: bool) -> Result<String, String> {
        if let Some(pass) = self.sessions.lock().unwrap().get(id).cloned() {
            return Ok(pass);
        }
        if remember {
            return self.db.secret(id);
        }
        Err("需要重新认证".into())
    }
}
