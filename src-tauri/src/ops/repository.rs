use crate::project_keys as keys;
pub(crate) mod releases;
use super::{Asset, Result};
use crate::repository::Repository;
use rusqlite::{params, Connection, Row};
use serde_json::{json, Value};

// 仅用于显式选择内置项目。落库沿用旧的空归属，避免迁移已有资源及凭据。
const DEMO_PROJECT_ID: &str = "builtin:demo";
const FAILURE: &str = "无法读取项目资源";
fn row(r: &Row<'_>) -> rusqlite::Result<Asset> {
    let mut asset: Asset =
        serde_json::from_str(&r.get::<_, String>(0)?).map_err(|_| rusqlite::Error::InvalidQuery)?;
    asset.key_ref = r.get(1)?;
    Ok(asset)
}
fn require_project<'a>(db: &Connection, project: &'a str) -> Result<&'a str> {
    if project == DEMO_PROJECT_ID {
        return Ok("");
    }
    if project.trim().is_empty() {
        return Err("请先选择或新建项目".into());
    }
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM dh_ops_project WHERE id=?1 AND deleted=0 AND user_deleted=0)",
            [project],
            |r| r.get::<_, bool>(0),
        )
        .map_err(|_| FAILURE)?
    {
        return Err("项目不存在".into());
    }
    Ok(project)
}
pub(crate) fn link(db: &Connection, connection: &str, project: &str) -> Result<()> {
    let project = require_project(db, project)?;
    db.execute("INSERT INTO dh_ops_link(connection_id,project_id) VALUES(?1,?2)
    ON CONFLICT(connection_id) DO UPDATE SET project_id=excluded.project_id,updated_at=CURRENT_TIMESTAMP",params![connection,project]).map_err(|_|"无法关联项目")?;
    Ok(())
}
impl Repository {
    pub fn owner(&self, id: &str) -> Result<String> {
        self.open()?.query_row("SELECT COALESCE((SELECT project_id FROM dh_ops_link WHERE connection_id=?1 AND deleted=0),'')",[id],|r|r.get(0)).map_err(|_|FAILURE.into())
    }
    pub fn require_project(&self, project: &str) -> Result<()> {
        self.require_existing(project)?;
        if keys::managed(self) {
            keys::guard(project)?;
        }
        Ok(())
    }
    pub fn require_existing(&self, project: &str) -> Result<()> {
        require_project(&self.open()?, project).map(|_| ())
    }
    pub fn init_ops(&self) -> Result<()> {
        let db = self.open()?;
        db.execute_batch("
        CREATE TABLE IF NOT EXISTS dh_ops_project(
            id TEXT PRIMARY KEY,name TEXT NOT NULL UNIQUE COLLATE NOCASE,
            created_at TEXT DEFAULT CURRENT_TIMESTAMP,updated_at TEXT DEFAULT CURRENT_TIMESTAMP,
            deleted INTEGER DEFAULT 0,user_deleted INTEGER DEFAULT 0);
        CREATE TABLE IF NOT EXISTS dh_ops_asset(
            id TEXT PRIMARY KEY,project_id TEXT NOT NULL,profile TEXT NOT NULL,key_ref TEXT NOT NULL,
            created_at TEXT DEFAULT CURRENT_TIMESTAMP,updated_at TEXT DEFAULT CURRENT_TIMESTAMP,
            deleted INTEGER DEFAULT 0,user_deleted INTEGER DEFAULT 0);
        CREATE INDEX IF NOT EXISTS dh_ops_project_assets ON dh_ops_asset(project_id,deleted);
        CREATE TABLE IF NOT EXISTS dh_ops_link(
            connection_id TEXT PRIMARY KEY,project_id TEXT NOT NULL,
            created_at TEXT DEFAULT CURRENT_TIMESTAMP,updated_at TEXT DEFAULT CURRENT_TIMESTAMP,
            deleted INTEGER DEFAULT 0,user_deleted INTEGER DEFAULT 0);").map_err(|_|FAILURE)?;
        db.execute_batch(releases::SCHEMA)
            .map_err(|_| FAILURE.into())
    }
    pub fn ops_inventory(&self) -> Result<Value> {
        let db = self.open()?;
        let query = |sql: &str,
                     f: fn(&Row<'_>) -> rusqlite::Result<Value>|
         -> rusqlite::Result<Vec<Value>> {
            let mut stmt = db.prepare(sql)?;
            let rows = stmt.query_map([], f)?;
            rows.collect()
        };
        let projects = query(
            "SELECT id,name FROM dh_ops_project WHERE deleted=0 AND user_deleted=0 ORDER BY rowid",
            |r| Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?})),
        )
        .map_err(|_| FAILURE)?;
        let assets=query("SELECT profile,key_ref FROM dh_ops_asset WHERE deleted=0 AND user_deleted=0 ORDER BY rowid",|r|Ok(row(r)?.public())).map_err(|_|FAILURE)?;
        let links=query("SELECT l.connection_id,l.project_id FROM dh_ops_link l JOIN dh_connection d ON d.id=l.connection_id WHERE d.deleted=0 AND d.user_deleted=0 AND l.deleted=0",|r|Ok(json!([r.get::<_,String>(0)?,r.get::<_,String>(1)?]))).map_err(|_|FAILURE)?;
        Ok(json!({"projects":projects,"assets":assets,"links":links}))
    }
    pub(super) fn project_name(&self, id: &str) -> Result<String> {
        if id.is_empty() {
            return Ok(super::DEMO_PROJECT.into());
        }
        self.open()?
            .query_row(
                "SELECT name FROM dh_ops_project WHERE id=?1 AND deleted=0 AND user_deleted=0",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| "项目不存在".into())
    }
    pub(super) fn save_project(&self, id: &str, name: &str, new: bool) -> Result<()> {
        let sql = if new {
            "INSERT INTO dh_ops_project(id,name) VALUES(?1,?2)"
        } else {
            "UPDATE dh_ops_project SET name=?2,updated_at=CURRENT_TIMESTAMP WHERE id=?1 AND deleted=0"
        };
        if self.open()?.execute(sql, params![id, name]).ok() != Some(1) {
            return Err("名称重复或项目已失效".into());
        }
        Ok(())
    }
    pub(super) fn link_database(&self, connection: &str, project: &str) -> Result<()> {
        if let Some(t) = self.get(connection)?.0.tunnel {
            t.check_project(project)?;
        }
        self.require_project(project)?;
        let mut db = self.open()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| FAILURE)?;
        let before = self.owner(connection)?;
        let after = require_project(&tx, project)?;
        if before != after {
            if keys::managed(self) && self.has_copies(connection)? {
                return Err("请先处理该连接的回收副本".into());
            }
            if self.get(connection)?.1 {
                let pass = zeroize::Zeroizing::new(self.secret(connection)?);
                let store = "dev.datahub.desktop";
                keys::put(&tx, after, store, connection, pass.as_bytes())?;
                keys::remove(&tx, &before, store, connection)?;
            }
        }
        link(&tx, connection, project)?;
        tx.commit().map_err(|_| FAILURE.into())
    }
    pub(super) fn asset(&self, id: &str, kind: &str) -> Result<Asset> {
        let a=self.open()?.query_row("SELECT profile,key_ref FROM dh_ops_asset WHERE id=?1 AND deleted=0 AND user_deleted=0",[id],row).map_err(|_|"资源已失效")?;
        if a.kind != kind || a.id != id {
            return Err("资源类型错误".into());
        }
        if keys::managed(self) {
            keys::guard(&a.project)?;
        }
        a.check()?;
        Ok(a)
    }
    pub(super) fn docker_host(&self, a: &Asset) -> Result<Option<Asset>> {
        if a.via.is_empty() {
            return Ok(None);
        }
        let host = self.asset(&a.via, "ssh")?;
        if host.env != a.env || host.project != a.project {
            return Err("仅能选择同项目、同环境的 SSH 主机".into());
        }
        Ok(Some(host))
    }
    #[cfg(test)]
    pub(super) fn store_asset(&self, a: &mut Asset, old: Option<&Asset>) -> Result<()> {
        self.store_asset_secret(a, old, "", None)
    }
    pub(super) fn store_asset_secret(
        &self,
        a: &mut Asset,
        old: Option<&Asset>,
        store: &str,
        secret: Option<&str>,
    ) -> Result<()> {
        let mut conn = self.open()?;
        let db = conn.transaction().map_err(|_| FAILURE)?;
        // 模型的全局归属独立于内置项目。原有资源编辑时沿用已存归属。
        if a.kind == "model" && a.project == DEMO_PROJECT_ID {
            return Err("模型不能关联演示项目".into());
        }
        let existing_demo = old.is_some_and(|v| v.project.is_empty() && v.id == a.id);
        if !a.project.is_empty() || (a.kind != "model" && !existing_demo) {
            a.project = require_project(&db, &a.project)?.to_owned();
        }
        if a.kind == "docker" {
            self.docker_host(a)?;
        }
        let encode = |v: &Asset| serde_json::to_string(v).map_err(|_| FAILURE);
        let saved = if let Some(before) = old {
            db.execute("UPDATE dh_ops_asset SET profile=?1,key_ref=?2,updated_at=CURRENT_TIMESTAMP WHERE id=?3 AND profile=?4 AND key_ref=?5 AND deleted=0",params![encode(a)?,a.key_ref,a.id,encode(before)?,before.key_ref])
        } else {
            db.execute(
                "INSERT INTO dh_ops_asset(id,project_id,profile,key_ref) VALUES(?1,?2,?3,?4)",
                params![a.id, a.project, encode(a)?, a.key_ref],
            )
        };
        if saved.ok() != Some(1) {
            return Err("资源保存冲突，请刷新后重试".into());
        }
        if let Some(value) = secret {
            keys::put(&db, &a.project, store, &a.key_ref, value.as_bytes())?;
        }
        if let Some(prev) = old.filter(|prev| !prev.key_ref.is_empty() && prev.key_ref != a.key_ref)
        {
            keys::remove(&db, &prev.project, store, &prev.key_ref)?;
        }
        db.commit().map_err(|_| FAILURE)?;
        Ok(())
    }
}
