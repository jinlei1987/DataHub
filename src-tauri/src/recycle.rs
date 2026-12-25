use crate::{
    adapters::redis_connection,
    model::Profile,
    service::Service,
    vault::{Snapshot, Vault},
};
use redis::aio::MultiplexedConnection;
use serde_json::Value;
use std::time::Duration;
type Result<T> = std::result::Result<T, String>;
const REFUSED: &str = "仅限已认证的 Redis 7+ 单键 DEL，其他危险操作一律禁止";
const PASSWORD: &str = "密码不正确或连接不支持密码验证，未执行删除";
const SNAPSHOT: &str = r#"
local kind=redis.call('TYPE',KEYS[1]).ok
if kind~='string' and kind~='hash' and kind~='list' and kind~='set' and kind~='zset' then return nil end
if redis.call('MEMORY','USAGE',KEYS[1])>1048576 then return nil end
local data=redis.call('DUMP',KEYS[1])
if #data>1048576 then return nil end
return {data,redis.call('PTTL',KEYS[1]),redis.call('PEXPIRETIME',KEYS[1])}
"#;
// 原子核对版本和过期时刻。若另一个客户端改写过键，拒绝覆盖它的变更。
const GUARDED_DEL: &str = r#"
if redis.call('PEXPIRETIME',KEYS[1])~=tonumber(ARGV[2]) then return 0 end
if redis.call('DUMP',KEYS[1])~=ARGV[1] then return 0 end
return redis.call('DEL',KEYS[1])
"#;
#[derive(Default)]
pub struct Bin {
    pub edit: std::sync::Mutex<Option<crate::edit::Plan>>,
    pub lock: tokio::sync::Mutex<()>,
    pub vault: Vault,
}
pub fn check_target(p: &Profile, name: &str) -> Result<()> {
    if p.kind != "redis"
        || (!p.username.is_empty() && p.username != "default")
        || name.is_empty()
        || name.len() > 512
        || name.contains(char::is_control)
        || name.contains(['*', '?', '[', ']', '\u{fffd}'])
    {
        return Err(REFUSED.into());
    }
    p.validate()
}
impl Service {
    pub(crate) async fn verified(
        &self,
        p: &Profile,
        password: &str,
    ) -> Result<(MultiplexedConnection, Option<crate::ops::tunnel::Lease>)> {
        let (mut conn, lease) = redis_connection(self, p, password).await.map_err(|e| {
            if p.bastion.is_some() || p.tunnel.is_some() {
                e
            } else {
                PASSWORD.into()
            }
        })?;
        let mut auth = redis::cmd("AUTH");
        // 仅采用默认用户的单参数认证，拒绝没有设置密码的实例。
        auth.arg(password)
            .query_async::<String>(&mut conn)
            .await
            .map_err(|_| PASSWORD)?;
        Ok((conn, lease))
    }
    pub async fn guarded_delete(&self, id: &str, name: &str, password: &str) -> Result<()> {
        let _lock = self.bin.lock.try_lock().map_err(|_| "已有回收操作进行中")?;
        let (p, remember) = self.db.get(id)?;
        check_target(&p, name)?;
        let known = self.session_secret(id, remember)?;
        if password.trim().is_empty() || password != known {
            return Err(PASSWORD.into());
        }
        let (mut conn, _lease) = self.verified(&p, password).await?;
        let saved: Option<(Vec<u8>, i64, i64)> = redis::cmd("EVAL")
            .arg(SNAPSHOT)
            .arg(1)
            .arg(name)
            .query_async(&mut conn)
            .await
            .map_err(|_| "无法创建快照，请检查 Redis 版本与脚本权限")?;
        let (value, ttl, expires) =
            saved.ok_or("键不存在、类型不支持或体积超过 1 MiB，已阻止删除")?;
        if ttl == 0 || ttl < -1 {
            return Err("键已过期，请刷新".into());
        }
        // 先确认该账号在目标键上有恢复权限，无法检查时禁止删除。
        redis::cmd("ACL")
            .arg("DRYRUN")
            .arg("default")
            .arg("RESTORE")
            .arg(name)
            .arg(0)
            .arg(&value)
            .query_async::<String>(&mut conn)
            .await
            .map_err(|_| "无法验证 RESTORE 权限，未执行删除")?;
        let copy = Snapshot {
            edit: None,
            name: name.to_string(),
            value,
            ttl,
        };
        let item = uuid::Uuid::new_v4().to_string();
        let identity = format!("{id}:{item}");
        let encrypted = self.bin.vault.seal(&identity, &copy)?;
        self.db.stage(&item, id, &encrypted)?;
        // 读回校验，只有可解密的副本才能放行远端删除。
        let (owner, stored) = self.db.read_copy(&item)?;
        let verified = self.bin.vault.open(&identity, stored)?;
        if owner != id
            || verified.value != copy.value
            || verified.name != name
            || verified.ttl != ttl
        {
            return Err("副本校验失败，未执行删除".into());
        }
        let affected: i32 = redis::cmd("EVAL")
            .arg(GUARDED_DEL)
            .arg(1)
            .arg(name)
            .arg(&copy.value)
            .arg(expires)
            .query_async(&mut conn)
            .await
            .map_err(|_| "远端状态未知，请核实键和回收站，勿重复删除")?;
        if affected != 1 {
            self.db.finish(&item, false)?;
            return Err("键已被修改或过期，未执行删除".into());
        }
        self.db
            .mark_deleted(&item)
            .map_err(|_| "已删除，回收副本待核实".to_string())
    }
    pub async fn recover(&self, item: &str, restore: bool) -> Result<()> {
        let _lock = self.bin.lock.try_lock().map_err(|_| "已有回收操作进行中")?;
        if !restore {
            return self.db.finish(item, false);
        }
        let (id, data) = self.db.read_copy(item)?;
        let copy = self.bin.vault.open(&format!("{id}:{item}"), data)?;
        if copy
            .edit
            .as_ref()
            .is_some_and(|e| e["kind"] == "redisValue")
        {
            return self.restore_string(&id, item, copy).await;
        }
        if let Some(payload) = copy.edit {
            if payload["kind"] == "transfer" {
                return Err("仅支持核对传输记录，不会自动删除目标行".into());
            }
            return self.restore_edit(item, &id, payload).await;
        }
        let (p, remember) = self.db.get(&id)?;
        check_target(&p, &copy.name)?;
        let pass = self
            .session_secret(&id, remember)
            .map_err(|_| "请先重新连接原数据库，再恢复数据")?;
        let (mut conn, _lease) = redis_connection(self, &p, &pass).await?;
        self.db.read_copy(item)?;
        // 不使用 REPLACE，原键已被重建时保留两个版本。
        redis::cmd("RESTORE")
            .arg(&copy.name)
            .arg(copy.ttl.max(0))
            .arg(&copy.value)
            .query_async::<String>(&mut conn)
            .await
            .map_err(|_| "恢复失败，请检查同名键、权限或服务器状态。副本已保留")?;
        self.db.finish(item, true)
    }
    pub fn list_copies(&self) -> Result<Vec<Value>> {
        let _lock = self.bin.lock.try_lock().map_err(|_| "请稍后刷新回收站")?;
        let mut rows = self.db.records()?;
        for row in &mut rows {
            let id = row["id"].as_str().ok_or("回收记录损坏")?;
            let (owner, blob) = self.db.read_copy(id)?;
            let label = self
                .bin
                .vault
                .open(&format!("{owner}:{id}"), blob)
                .map(|s| {
                    if let Some(change) = s.edit {
                        row["kind"] = change["kind"].clone();
                        if row["kind"] == "transfer" {
                            row["count"] =
                                serde_json::json!(change["data"]["rows"].as_array().map(Vec::len))
                        }
                        if row["kind"] == "cell" || row["kind"] == "batch" {
                            let summary = |item: &Value, old: &Value| {
                                let safe = |key: &str, v: &Value| -> String {
                                    let Some(text) = v.as_str() else {
                                        return "NULL".into();
                                    };
                                    if !crate::redis_value::safe(key)
                                        || !crate::redis_value::safe(text)
                                        || text.len() > 96
                                        || text.starts_with(['[', '{'])
                                    {
                                        return "******".into();
                                    }
                                    v.to_string()
                                };
                                let keys = item["keys"]
                                    .as_object()
                                    .into_iter()
                                    .flatten()
                                    .map(|(k, v)| format!("{k}={}", safe(k, v)))
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let col = item["column"].as_str().unwrap_or_default();
                                format!(
                                    "{keys} · {col}  {} → {}",
                                    safe(col, &item["value"]),
                                    safe(col, old)
                                )
                            };
                            row["diff"] = if row["kind"] == "cell" {
                                serde_json::json!([summary(&change, &change["old"])])
                            } else {
                                serde_json::json!(change["cells"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .enumerate()
                                    .map(|(i, c)| summary(c, &change["old"][i]))
                                    .collect::<Vec<_>>())
                            };
                        }
                        if row["kind"] == "design" {
                            row["diff"] = serde_json::json!(change["design"]["columns"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|c| c.as_str().unwrap_or_default())
                                .collect::<Vec<_>>());
                        }
                        if row["kind"] == "schema" {
                            row["diff"] = serde_json::json!(change["edits"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|f| format!(
                                    "{} · {} → {}",
                                    f["name"],
                                    f["type"],
                                    if f["original"] == "" {
                                        "保留新增字段"
                                    } else {
                                        f["original"].as_str().unwrap_or_default()
                                    }
                                ))
                                .collect::<Vec<_>>());
                        }
                        if change["addOnly"] == true {
                            row["kind"] = Value::String("add".into());
                        }
                        if row["kind"] == "add" || row["kind"] == "design" {
                            let fields = if row["kind"] == "design" {
                                &change["definition"]["original"]["fields"]
                            } else {
                                &change["definition"]
                            };
                            row["previousFields"] = Value::Array(
                                fields
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .map(|f| serde_json::json!({"name":f["name"],"type":f["type"]}))
                                    .collect(),
                            );
                        }
                    }
                    s.name
                })
                .unwrap_or_else(|_| "无法解密".into());
            row["label"] = Value::String(label);
        }
        Ok(rows)
    }
}
pub async fn bounded(future: impl std::future::Future<Output = Result<()>>) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(15), future)
        .await
        .map_err(|_| "操作超时，请刷新核实原键及回收副本")?
}
