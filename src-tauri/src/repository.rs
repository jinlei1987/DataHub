use crate::credentials::{delete_generic_password, get_generic_password, set_generic_password};
use crate::model::Profile;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::PathBuf;

const STORE: &str = "dev.datahub.desktop";
pub struct Repository(pub PathBuf);
const FAILED: &str = "无法读写本地连接配置";
type Result<T> = std::result::Result<T, String>;
impl Repository {
    pub fn init(&self) -> rusqlite::Result<()> {
        Connection::open(&self.0)?.execute_batch(
        "CREATE TABLE IF NOT EXISTS dh_connection (
         id TEXT PRIMARY KEY, profile TEXT NOT NULL, remembered INTEGER NOT NULL DEFAULT 0,
         created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
         deleted INTEGER NOT NULL DEFAULT 0, user_deleted INTEGER NOT NULL DEFAULT 0);
         CREATE INDEX IF NOT EXISTS idx_dh_active ON dh_connection(deleted,user_deleted,created_at);")
    }
    pub(crate) fn open(&self) -> Result<Connection> {
        Connection::open(&self.0).map_err(|_| FAILED.into())
    }
    pub fn list(&self) -> Result<Vec<Value>> {
        let c = self.open()?;
        let mut stmt=c.prepare("SELECT id,profile,remembered FROM dh_connection WHERE deleted=0 AND user_deleted=0 ORDER BY created_at").map_err(|_|FAILED)?;
        let items = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            })
            .map_err(|_| FAILED)?;
        items
            .map(|r| {
                let (id, s, remembered) = r.map_err(|_| FAILED)?;
                let p: Profile = serde_json::from_str(&s).map_err(|_| FAILED)?;
                Ok(json!({"id":id,"profile":p,"remembered":remembered}))
            })
            .collect()
    }
    #[cfg(test)]
    pub fn insert(&self, p: &Profile, password: Option<&str>) -> Result<String> {
        // 测试夹具模拟项目功能引入前保存的无归属连接。
        self.insert_profile(p, password, None)
    }
    pub fn insert_project(
        &self,
        p: &Profile,
        password: Option<&str>,
        project: &str,
    ) -> Result<String> {
        self.require_project(project)?;
        self.insert_profile(p, password, Some(project))
    }
    fn insert_profile(
        &self,
        p: &Profile,
        password: Option<&str>,
        project: Option<&str>,
    ) -> Result<String> {
        p.validate()?;
        let id = uuid::Uuid::new_v4().to_string();
        let config = serde_json::to_string(p).map_err(|_| FAILED)?;
        let mut db = self.open()?;
        if let Some(secret) = password {
            set_generic_password(STORE, &id, secret.as_bytes())
                .map_err(|_| "保存到系统凭据存储失败，请取消记住密码后重试")?
        }
        let result = (|| -> Result<()> {
            let tx = db.transaction().map_err(|_| FAILED)?;
            tx.execute(
                "INSERT INTO dh_connection (id,profile,remembered) VALUES (?1,?2,?3)",
                params![id, config, password.is_some()],
            )
            .map_err(|_| FAILED)?;
            if let Some(project) = project {
                crate::ops::repository::link(&tx, &id, project)?;
            }
            tx.commit().map_err(|_| FAILED.to_string())
        })();
        if let Err(e) = result {
            if password.is_some() {
                let _ = delete_generic_password(STORE, &id);
            }
            return Err(e);
        }
        Ok(id)
    }
    pub fn get(&self, id: &str) -> Result<(Profile, bool)> {
        let (s,remembered):(String,bool)=self.open()?.query_row("SELECT profile,remembered FROM dh_connection WHERE id=?1 AND deleted=0 AND user_deleted=0",[id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|"连接不存在")?;
        let profile = serde_json::from_str(&s).map_err(|_| FAILED)?;
        Ok((profile, remembered))
    }
    pub fn secret(&self, id: &str) -> Result<String> {
        String::from_utf8(get_generic_password(STORE, id).map_err(|err| {
            if err == crate::credentials::Error::Missing {
                "需要重新认证"
            } else {
                "请授权访问 系统凭据存储"
            }
        })?)
        .map_err(|_| FAILED.into())
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        let (_, remembered) = self.get(id)?;
        if remembered {
            delete_generic_password(STORE, id).map_err(|_| "无法移除系统凭据存储凭证")?
        }
        self.open()?.execute("UPDATE dh_connection SET remembered=0,user_deleted=1,updated_at=CURRENT_TIMESTAMP WHERE id=?1",[id]).map_err(|_|FAILED)?;
        Ok(())
    }
}

impl Repository {
    pub fn update(&self, id: &str, p: &Profile, password: Option<&str>) -> Result<()> {
        p.validate()?;
        let (_, saved) = self.get(id)?;
        let old = if saved {
            match self.secret(id) {
                Ok(value) => Some(value),
                Err(e) if e == "需要重新认证" => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        let mut db = self.open()?;
        let tx = db.transaction().map_err(|_| FAILED)?;
        let config = serde_json::to_string(p).map_err(|_| FAILED)?;
        if tx.execute("UPDATE dh_connection SET profile=?1, remembered=?2, updated_at=CURRENT_TIMESTAMP WHERE id=?3 AND deleted=0 AND user_deleted=0",params![config,password.is_some(),id]).map_err(|_|FAILED)?!=1{
            return Err(FAILED.into())
        }
        let changed = old.as_deref() != password;
        let write_key = |value: Option<&str>| match value {
            Some(s) => set_generic_password(STORE, id, s.as_bytes()),
            None => delete_generic_password(STORE, id),
        };
        if changed {
            write_key(password).map_err(|_| "系统凭据存储更新失败，未保存连接")?;
        }
        if tx.commit().is_err() {
            // SQLite 与系统凭据存储无法共用事务，数据库失败时补偿系统凭据存储。
            if changed {
                write_key(old.as_deref())
                    .map_err(|_| "保存失败，请核查系统凭据存储中的连接密码")?;
            }
            return Err(FAILED.into());
        }
        Ok(())
    }
}
