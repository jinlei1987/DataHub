use crate::{adapters, model::Profile, repository::Repository};
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf, sync::Mutex, time::Duration};
use tokio::sync::oneshot;

pub struct Service {
    pub links: crate::ops::managed::Links,
    pub pool: crate::ops::engine::Pool,
    // 配置与凭据必须成对读写，避免并发查询取得另一目标的口令。
    pub credentials: Mutex<()>,
    pub drivers: crate::drivers::DriverStore,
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
            || !matches!(
                action,
                "test"
                    | "catalog"
                    | "query"
                    | "describe"
                    | "script"
                    | "browse"
                    | "metadata"
                    | "diagnostic"
                    | "estimate"
                    | "mongo_page"
                    | "mongo_indexes"
            )
            || (matches!(action, "mongo_page" | "mongo_indexes") && p.kind != "mongo")
            || (matches!(
                action,
                "browse" | "metadata" | "diagnostic" | "estimate" | "script"
            ) && !matches!(p.kind.as_str(), "postgres" | "mysql"))
            || (action == "describe"
                && (!matches!(p.kind.as_str(), "mysql" | "postgres")
                    || text.is_empty()
                    || text.chars().count() > 129))
        {
            return Err("请求无效或文本超出上限".into());
        }
        tokio::time::timeout(Duration::from_secs(21), async {
            match p.kind.as_str() {
                "redis" => adapters::redis_request(self, p, password, action, text).await,
                "mongo" => {
                    let (target, _lease) = self.route(p).await?;
                    adapters::mongo_request(&target, password, action, text).await
                }
                _ => adapters::jdbc(self, p, password, action, text).await,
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
        let (profile, password) = {
            let _credentials = self.credentials.lock().unwrap();
            let (profile, remember) = self.db.scoped(id)?;
            (profile, self.session_secret(id, remember)?)
        };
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
            crate::scope::root(id),
            profile.kind,
            action,
            outcome.is_ok()
        );
        outcome
    }
}

impl Service {
    pub fn session_secret(&self, id: &str, remember: bool) -> Result<String, String> {
        let id = crate::scope::root(id);
        if let Some(pass) = self.sessions.lock().unwrap().get(id).cloned() {
            return Ok(pass);
        }
        if remember {
            let pass = self.db.secret(id)?;
            self.sessions
                .lock()
                .unwrap()
                .insert(id.to_owned(), pass.clone());
            return Ok(pass);
        }
        Err("需要重新认证".into())
    }
}

impl Service {
    pub fn edit_secret(&self, id: &str, p: &Profile, pass: &str) -> Result<String, String> {
        p.validate()?;
        let _credentials = self.credentials.lock().unwrap();
        let (old, remember) = self.db.get(id)?;
        if old.kind != p.kind {
            return Err("变更数据库类型请新建连接".into());
        }
        if let Some(route) = &p.tunnel {
            route.check_project(&self.db.owner(id)?)?;
        }
        let moved = old.tunnel != p.tunnel
            || !crate::bastion::same_target(&old.bastion, &p.bastion)
            || old.host != p.host
            || old.port != p.port
            || old.database != p.database
            || old.server != p.server
            || old.username != p.username;
        if moved && self.db.has_copies(id)? {
            return Err("此连接仍有回收副本，不能修改目标或账号。可使用复制连接。".into());
        }
        // 自定义驱动可读取传入的口令，切换驱动或 TLS 也必须重新输入。
        if pass.is_empty() && (moved || old.driver_id != p.driver_id || old.tls != p.tls) {
            return Err("目标、账号、驱动或 TLS 已变化，请重新输入密码".into());
        }
        if pass.is_empty() {
            return self
                .session_secret(id, remember)
                .map_err(|_| "请重新输入当前连接密码".to_string());
        }
        Ok(pass.to_owned())
    }
    pub async fn update_connection(
        &self,
        id: &str,
        p: &Profile,
        pass: &str,
        remember: bool,
    ) -> Result<(), String> {
        let busy = "连接正忙，请等待当前操作结束";
        let _guard = self.bin.lock.try_lock().map_err(|_| busy)?;
        let mut transfer = self.transfer.try_lock().map_err(|_| busy)?;
        let password = self.edit_secret(id, p, pass)?;
        self.run(p, &password, "test", "").await?;
        let _lease = self.drivers.access.read().await;
        if crate::model::JDBC.contains(&p.kind.as_str()) {
            self.resolve_driver(p)?;
        }
        let _credentials = self.credentials.lock().unwrap();
        self.db
            .update(id, p, remember.then_some(password.as_str()))?;
        self.sessions.lock().unwrap().insert(id.into(), password);
        if transfer.as_ref().is_some_and(|plan| plan.uses(id)) {
            *transfer = None;
        }
        let mut edit = self.bin.edit.lock().unwrap();
        if edit
            .as_ref()
            .is_some_and(|plan| crate::scope::root(&plan.id) == id)
        {
            *edit = None;
        }
        Ok(())
    }
}
