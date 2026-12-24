use crate::{adapters::jdbc_payload, service::Service, vault::Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;
const BUSY: &str = "已有编辑或回收操作进行中";
const STALE: &str = "编辑预览已失效，请重新核对";
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldEdit {
    original: String,
    name: String,
    #[serde(rename = "type")]
    data_type: String,
    length: Option<u32>,
    scale: Option<u32>,
    nullable: bool,
    #[serde(rename = "defaultMode")]
    default_mode: String,
    #[serde(rename = "defaultValue")]
    default_value: String,
    comment: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CellChange {
    column: String,
    value: Option<String>,
    keys: BTreeMap<String, String>,
    version: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<CellChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<FieldEdit>,
    pub kind: String,
    pub table: String,
    pub column: String,
    pub value: Option<String>,
    #[serde(default)]
    pub keys: BTreeMap<String, String>,
    #[serde(default)]
    pub version: String,
}

pub struct Plan {
    pub id: String,
    pub token: String,
    pub created: Instant,
    payload: Value,
}
impl Plan {
    pub fn expired(&self) -> bool {
        self.created.elapsed() >= Duration::from_secs(300)
    }
}

impl Service {
    pub async fn edit_preview(&self, id: &str, change: Change) -> Result<Value> {
        let _guard = self.bin.lock.try_lock().map_err(|_| BUSY)?;
        let (p, password) = self.endpoint(id)?;
        if password.trim().is_empty() {
            return Err("无密码连接禁止编辑".into());
        }
        if !matches!(
            change.kind.as_str(),
            "batch" | "cell" | "rename" | "comment" | "add" | "schema"
        ) || (change.kind == "schema") == change.edits.is_empty()
            || (change.kind == "batch") == change.cells.is_empty()
            || change.cells.len() > 100
            || change.cells.iter().any(|c| {
                c.column.is_empty()
                    || c.column.len() > 192
                    || c.keys.is_empty()
                    || c.keys.len() > 32
                    || c.keys.iter().any(|(k, v)| k.len() > 192 || v.len() > 4096)
                    || c.version.len() != 64
                    || c.value.as_ref().is_some_and(|v| v.len() > 65536)
            })
            || change.edits.len() > 128
            || change.edits.iter().any(|e| {
                e.original.len() > 256
                    || e.name.is_empty()
                    || e.name.len() > 256
                    || e.data_type.len() > 48
                    || e.default_value.len() > 16384
                    || e.comment.len() > 16384
                    || !matches!(
                        e.default_mode.as_str(),
                        "none" | "null" | "constant" | "now"
                    )
            })
            || change.table.len() > 512
            || change.column.len() > 192
            || change.value.as_ref().is_some_and(|v| v.len() > 65536)
            || change.keys.len() > 32
            || change
                .keys
                .iter()
                .any(|(k, v)| k.len() > 192 || v.len() > 4096)
            || change.version.len() > 64
        {
            return Err("编辑参数无效".into());
        }
        let mut payload = json!(change);
        let check = jdbc_payload(self, &p, &password, "edit_preview", payload.clone()).await?;
        if payload["kind"] == "batch" {
            let n = payload["cells"].as_array().ok_or(STALE)?.len();
            for key in ["old", "after", "versions"] {
                if check[key].as_array().map(Vec::len) != Some(n) {
                    return Err(STALE.into());
                }
            }
            payload["versions"] = check["versions"].clone();
        }
        if payload["kind"] == "schema" {
            if !check["definition"].is_array()
                || !check["after"].is_array()
                || !check["sql"].is_string()
            {
                return Err("驱动未返回可恢复的定义".into());
            }
            payload["addOnly"] = json!(check["modified"] == false);
        }
        let token = Uuid::new_v4().to_string();
        let response = json!({"token":token,"sql":check["sql"],"old":check["old"]});
        for field in ["definition", "old", "after"] {
            payload[field] = check[field].clone()
        }
        *self.bin.edit.lock().unwrap() = Some(Plan {
            id: id.into(),
            token,
            created: Instant::now(),
            payload,
        });
        Ok(response)
    }
    pub async fn edit_apply(&self, token: &str, password: &str) -> Result<()> {
        let _guard = self.bin.lock.try_lock().map_err(|_| BUSY)?;
        let id = {
            let pending = self.bin.edit.lock().unwrap();
            pending
                .as_ref()
                .filter(|x| !x.expired() && x.token == token)
                .ok_or(STALE)?
                .id
                .clone()
        };
        let (p, known) = self.endpoint(&id)?;
        if password.trim().is_empty() || password != known {
            return Err("当前连接密码不正确，未执行变更".into());
        }
        // 写入前以新连接验证目标密码。实际执行时再次检查元数据和原行。
        self.run(&p, password, "test", "").await?;
        let plan = self
            .bin
            .edit
            .lock()
            .unwrap()
            .take()
            .filter(|x| x.token == token && !x.expired())
            .ok_or(STALE)?;
        let payload = plan.payload;
        let item = Uuid::new_v4().to_string();
        let identity = format!("{id}:{item}");
        let label = format!(
            "{} · {}",
            payload["table"].as_str().ok_or(STALE)?,
            payload["column"].as_str().ok_or(STALE)?
        );
        let copy = Snapshot {
            name: label,
            value: vec![],
            ttl: 0,
            edit: Some(payload.clone()),
        };
        let encrypted = self.bin.vault.seal(&identity, &copy)?;
        self.db.stage(&item, &id, &encrypted)?;
        let (owner, blob) = self.db.read_copy(&item)?;
        let verified = self.bin.vault.open(&identity, blob)?;
        if owner != id || verified.edit.as_ref() != Some(&payload) {
            return Err("无法验证编辑副本，已阻止写入".into());
        }
        let result = jdbc_payload(self, &p, password, "edit_apply", payload).await;
        match result {
            Ok(_) => self
                .db
                .mark_deleted(&item)
                .map_err(|_| "变更已提交，请核对回收站记录".into()),
            Err(message) => {
                // 网络或进程异常无法判断提交状态。只移除服务端已明确拒绝的副本。
                if [
                    "原行已变化",
                    "字段定义已变化",
                    "整批已回滚",
                    "已回滚",
                    "内容未变化",
                ]
                .iter()
                .any(|why| message.contains(why))
                {
                    self.db.finish(&item, false)?;
                }
                Err(message)
            }
        }
    }
    pub async fn restore_edit(&self, item: &str, id: &str, payload: Value) -> Result<()> {
        if payload["kind"] == "add" || payload["addOnly"] == true {
            return Err("新增列可能已有数据，禁止自动删列".into());
        }
        let (p, password) = self
            .endpoint(id)
            .map_err(|_| "请先重新连接原数据库，再恢复修改".to_owned())?;
        self.db.read_copy(item)?;
        jdbc_payload(self, &p, &password, "edit_restore", payload).await?;
        self.db.finish(item, true)
    }
}
