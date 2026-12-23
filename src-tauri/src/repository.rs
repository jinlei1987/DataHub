use crate::model::Profile;
use rusqlite::{params, Connection};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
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
    fn open(&self) -> Result<Connection> {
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
    pub fn insert(&self, p: &Profile, password: Option<&str>) -> Result<String> {
        p.validate()?;
        let id = uuid::Uuid::new_v4().to_string();
        let config = serde_json::to_string(p).map_err(|_| FAILED)?;
        let db = self.open()?;
        if let Some(secret) = password {
            set_generic_password(STORE, &id, secret.as_bytes())
                .map_err(|_| "保存到钥匙串失败，请取消记住密码后重试")?
        }
        if db
            .execute(
                "INSERT INTO dh_connection (id,profile,remembered) VALUES (?1,?2,?3)",
                params![id, config, password.is_some()],
            )
            .is_err()
        {
            if password.is_some() {
                let _ = delete_generic_password(STORE, &id);
            }
            return Err(FAILED.into());
        }
        Ok(id)
    }
    pub fn get(&self, id: &str) -> Result<(Profile, bool)> {
        let (s,remembered):(String,bool)=self.open()?.query_row("SELECT profile,remembered FROM dh_connection WHERE id=?1 AND deleted=0 AND user_deleted=0",[id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|"连接不存在")?;
        let profile = serde_json::from_str(&s).map_err(|_| FAILED)?;
        Ok((profile, remembered))
    }
    pub fn secret(&self, id: &str) -> Result<String> {
        String::from_utf8(
            get_generic_password(STORE, id).map_err(|_| "请授权访问钥匙串或重新新建连接")?,
        )
        .map_err(|_| FAILED.into())
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        let (_, remembered) = self.get(id)?;
        if remembered {
            delete_generic_password(STORE, id).map_err(|_| "无法移除钥匙串凭证")?
        }
        self.open()?.execute("UPDATE dh_connection SET remembered=0,user_deleted=1,updated_at=CURRENT_TIMESTAMP WHERE id=?1",[id]).map_err(|_|FAILED)?;
        Ok(())
    }
}
