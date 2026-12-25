// 本机发布历史只保存可核对的版本标识。禁止序列化整个预览、选项或引擎错误。
use super::*;
use uuid::Uuid;
pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS dh_ops_release(
 id TEXT PRIMARY KEY, scope TEXT NOT NULL, container_id TEXT NOT NULL, result_id TEXT,
 name TEXT NOT NULL, previous_image TEXT NOT NULL, next_image TEXT NOT NULL,
 previous_digest TEXT NOT NULL, next_digest TEXT NOT NULL,
 rollback INTEGER NOT NULL, outcome INTEGER NOT NULL DEFAULT 0,
 created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
 deleted INTEGER NOT NULL DEFAULT 0,user_deleted INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS dh_ops_release_scope ON dh_ops_release(scope,deleted,user_deleted,created_at DESC);";
const ERROR: &str = "本机发布记录写入失败";
pub(crate) struct Journal<'a> {
    pub db: &'a Repository,
    pub scope: String,
}
pub(crate) struct Record<'a> {
    db: &'a Repository,
    id: String,
}
impl<'a> Journal<'a> {
    pub fn begin(&self, summary: &Value) -> Result<Record<'a>> {
        let id = Uuid::new_v4().to_string();
        let from = &summary["current"];
        let to = &summary["next"];
        let insert = "INSERT INTO dh_ops_release(
            id,scope,container_id,name,previous_image,next_image,previous_digest,next_digest,rollback
        ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)";
        self.db
            .open()?
            .execute(
                insert,
                params![
                    id,
                    self.scope,
                    from["id"].as_str(),
                    from["name"].as_str(),
                    from["image"].as_str(),
                    to["image"].as_str(),
                    from["digest"].as_str(),
                    to["digest"].as_str(),
                    summary["rollback"].as_bool()
                ],
            )
            .map_err(|_| ERROR)?;
        Ok(Record { db: self.db, id })
    }
    pub fn list(&self, page: u32) -> Result<Value> {
        let db = self.db.open()?;
        let query = "SELECT id,created_at,name,previous_image,next_image,previous_digest,
                    next_digest,rollback,outcome,result_id,container_id
             FROM dh_ops_release WHERE scope=?1 AND deleted=0 AND user_deleted=0
             ORDER BY created_at DESC,rowid DESC LIMIT 51 OFFSET ?2";
        let mut stmt = db.prepare(query).map_err(|_| FAILURE)?;
        let rows = stmt
            .query_map(params![self.scope, u64::from(page) * 50], |r| {
                let text = |i: usize| r.get::<_, String>(i);
                Ok(json!({
                    "id":text(0)?, "time":format!("{}Z",text(1)?.replace(' ',"T")),
                    "name":text(2)?, "before":text(3)?, "after":text(4)?,
                    "beforeId":text(5)?, "afterId":text(6)?, "rollback":r.get::<_,bool>(7)?,
                    "status":r.get::<_,i32>(8)?, "created":r.get::<_,Option<String>>(9)?,
                    "container":text(10)?
                }))
            })
            .map_err(|_| FAILURE)?;
        let mut records = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| FAILURE)?;
        let more = records.len() > 50;
        records.truncate(50);
        Ok(json!({"rows":records,"more":more}))
    }
}
impl Record<'_> {
    // 0 表示尚未取得结果（包括应用中断），1 完成，2 失败或结果未知，3 已自动恢复。
    pub fn finish(&self, result: &Result<Value>) -> Result<()> {
        let (state, created) = match result {
            Ok(v) if v["failed"] == true => (3, v["created"].as_str()),
            Ok(v) if v["created"].is_string() => (1, v["created"].as_str()),
            _ => (2, None),
        };
        let query = "UPDATE dh_ops_release SET outcome=?1,result_id=?2,updated_at=CURRENT_TIMESTAMP
             WHERE id=?3 AND outcome=0";
        let affected = self
            .db
            .open()?
            .execute(query, params![state, created, self.id])
            .map_err(|_| ERROR)?;
        if affected != 1 {
            return Err(ERROR.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_reopens_scoped_and_redacted() {
        let path = std::env::temp_dir().join(format!("{}.sqlite", Uuid::new_v4()));
        let db = Repository(path.clone());
        db.init_ops().unwrap();
        let entry = json!({"current":{"id":"a","name":"web","image":"demo:1","digest":"one","env":"private-value"},"next":{"image":"demo:2","digest":"two"},"rollback":false});
        let log = Journal {
            db: &db,
            scope: "store".into(),
        };
        log.begin(&entry)
            .unwrap()
            .finish(&Ok(json!({"created":"b"})))
            .unwrap();
        log.begin(&entry)
            .unwrap()
            .finish(&Err("private-error".into()))
            .unwrap();
        log.begin(&entry)
            .unwrap()
            .finish(&Ok(json!({"created":"c","failed":true})))
            .unwrap();
        log.begin(&entry).unwrap();
        let db = Repository(path.clone());
        db.init_ops().unwrap();
        let history = Journal {
            db: &db,
            scope: "store".into(),
        }
        .list(0)
        .unwrap();
        assert_eq!(history["rows"][0]["status"], 0);
        assert_eq!(history["rows"][1]["status"], 3);
        assert_eq!(history["rows"][2]["status"], 2);
        assert_eq!(history["rows"][3]["created"], "b");
        assert!(!history.to_string().contains("private-"));
        assert_eq!(
            Journal {
                db: &db,
                scope: "other".into()
            }
            .list(0)
            .unwrap()["rows"],
            json!([])
        );
        std::fs::remove_file(path).unwrap();
    }
}
