//! 本地持久化与远端删除无法共享事务。先提交加密副本，再尝试删除，超时保留待核实记录。
use crate::repository::Repository;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
pub const RETENTION: i64 = 7 * 24 * 60 * 60;
const FAIL: &str = "回收站存储不可用，已停止操作";
type Result<T> = std::result::Result<T, String>;
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
impl Repository {
    fn bin_db(&self) -> Result<Connection> {
        let db = Connection::open(&self.0).map_err(|_| FAIL)?;
        db.execute_batch("PRAGMA secure_delete=ON; PRAGMA synchronous=FULL;")
            .map_err(|_| FAIL)?;
        Ok(db)
    }
    pub fn init_bin(&self) -> Result<()> {
        self.bin_db()?.execute_batch("CREATE TABLE IF NOT EXISTS dh_recycle(
       id TEXT PRIMARY KEY,connection_id TEXT NOT NULL, payload BLOB, state INTEGER NOT NULL DEFAULT 0,
       created_at INTEGER NOT NULL,updated_at INTEGER NOT NULL,expires_at INTEGER NOT NULL,
       user_deleted INTEGER NOT NULL DEFAULT 0,deleted INTEGER NOT NULL DEFAULT 0);
       CREATE INDEX IF NOT EXISTS idx_dh_expire ON dh_recycle(deleted,expires_at);
       CREATE INDEX IF NOT EXISTS idx_dh_owner ON dh_recycle(connection_id,deleted);").map_err(|_|FAIL)?;
        self.expire(now())
    }
    pub fn stage(&self, id: &str, owner: &str, payload: &[u8]) -> Result<()> {
        let t = now();
        self.bin_db()?.execute("INSERT INTO dh_recycle(id,connection_id,payload,created_at,updated_at,expires_at) VALUES(?1,?2,?3,?4,?4,?5)",params![id,owner,payload,t,t+RETENTION]).map_err(|_|FAIL)?;
        Ok(())
    }
    pub fn mark_deleted(&self, id: &str) -> Result<()> {
        let t = now();
        let count=self.bin_db()?.execute("UPDATE dh_recycle SET state=1,created_at=?2,updated_at=?2,expires_at=?3 WHERE id=?1 AND deleted=0",params![id,t,t+RETENTION]).map_err(|_|FAIL)?;
        if count != 1 {
            return Err(FAIL.into());
        }
        Ok(())
    }
    pub fn expire(&self, at: i64) -> Result<()> {
        self.bin_db()?.execute("UPDATE dh_recycle SET payload=NULL,deleted=1,state=4,updated_at=?1 WHERE deleted=0 AND expires_at<=?1",[at]).map_err(|_|FAIL)?;
        Ok(())
    }
    pub fn has_copies(&self, id: &str) -> Result<bool> {
        self.bin_db()?
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM dh_recycle WHERE (connection_id=?1 OR (connection_id>=?1 || '/' AND connection_id<?1 || '0')) AND deleted=0)",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| FAIL.into())
    }
    pub fn records(&self) -> Result<Vec<Value>> {
        self.expire(now())?;
        let db = self.bin_db()?;
        let mut stmt=db.prepare("SELECT id,connection_id,state,created_at,expires_at FROM dh_recycle WHERE deleted=0 ORDER BY created_at DESC").map_err(|_|FAIL)?;
        let rows=stmt.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"owner":r.get::<_,String>(1)?,"pending":r.get::<_,i64>(2)?==0,"created":r.get::<_,i64>(3)?,"expires":r.get::<_,i64>(4)?}))).map_err(|_|FAIL)?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|_| FAIL.into())
    }
    pub fn read_copy(&self, id: &str) -> Result<(String, Vec<u8>)> {
        self.bin_db()?.query_row("SELECT connection_id,payload FROM dh_recycle WHERE id=?1 AND deleted=0 AND expires_at>?2",params![id,now()],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|"记录不存在或已过期".into())
    }
    pub fn finish(&self, id: &str, restored: bool) -> Result<()> {
        let n=self.bin_db()?.execute("UPDATE dh_recycle SET payload=NULL,deleted=1,user_deleted=?2,state=?3,updated_at=?4 WHERE id=?1 AND deleted=0",params![id,!restored,if restored{2}else{3},now()]).map_err(|_|FAIL)?;
        if n == 0 {
            return Err("记录已处理".into());
        }
        Ok(())
    }
}
