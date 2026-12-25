use crate::{adapters::jdbc_payload, model::Profile, service::Service};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
type Result<T> = std::result::Result<T, String>;
const BUSY: &str = "已有数据传输操作正在进行";
const EXPIRED: &str = "传输预检过期，请重新预检";
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub source: String,
    pub destination: String,
    #[serde(default)]
    pub mapping: std::collections::BTreeMap<String, String>,
    pub source_table: String,
    pub destination_table: String,
}
pub struct Plan {
    pub token: String,
    request: Request,
    created: Instant,
    data: Value,
}
impl Plan {
    pub fn uses(&self, id: &str) -> bool {
        crate::scope::root(&self.request.source) == id
            || crate::scope::root(&self.request.destination) == id
    }
    pub fn expired(&self) -> bool {
        self.created.elapsed() >= Duration::from_secs(300)
    }
}
impl Service {
    pub(crate) fn endpoint(&self, id: &str) -> Result<(Profile, String)> {
        let (p, remember) = self.db.scoped(id)?;
        p.validate()?;
        if !matches!(p.kind.as_str(), "postgres" | "mysql") || p.database.is_empty() {
            return Err("仅支持指定数据库的 MySQL / PostgreSQL 连接".into());
        }
        let pass = self.session_secret(id, remember)?;
        Ok((p, pass))
    }
    pub async fn preview(&self, request: Request) -> Result<Value> {
        let mut slot = self.transfer.try_lock().map_err(|_| BUSY)?;
        *slot = None;
        let (src, read_pass) = self.endpoint(&request.source)?;
        let (dst, write_pass) = self.endpoint(&request.destination)?;
        if write_pass.trim().is_empty() {
            return Err("目标连接必须已设置密码".into());
        }
        let same_server = src.tunnel == dst.tunnel
            && src.resolved_port().await? == dst.resolved_port().await?
            && (src.host.eq_ignore_ascii_case(&dst.host)
                || (["localhost", "127.0.0.1"].contains(&src.host.as_str())
                    && ["localhost", "127.0.0.1"].contains(&dst.host.as_str())));
        let table_id = |name: &str| name.strip_prefix("public.").unwrap_or(name).to_lowercase();
        if same_server
            && src.database.eq_ignore_ascii_case(&dst.database)
            && table_id(&request.source_table) == table_id(&request.destination_table)
        {
            return Err("源表和目标表不能相同".into());
        }
        if [&request.source_table, &request.destination_table]
            .iter()
            .any(|name| name.is_empty() || name.len() > 512)
        {
            return Err("请选择源表和目标表".into());
        }
        let mut data = jdbc_payload(
            self,
            &src,
            &read_pass,
            "transfer_read",
            json!({"table":request.source_table}),
        )
        .await?;
        let original = data["columns"].clone();
        let columns = data["columns"].as_array_mut().ok_or("缺少源字段")?;
        let mut matched = 0;
        let mut used = std::collections::HashSet::new();
        for field in columns {
            let name = field["name"].as_str().ok_or("无效列名")?;
            if let Some(dst) = request.mapping.get(name) {
                matched += 1;
                field["name"] = json!(dst);
            }
            if !used.insert(field["name"].as_str().ok_or("列名错误")?.to_owned()) {
                return Err("目标字段不能重复".into());
            }
        }
        if matched != request.mapping.len() {
            return Err("映射中的源字段已变化".into());
        }
        let checked = jdbc_payload(
            self,
            &dst,
            &write_pass,
            "transfer_check",
            json!({"table":request.destination_table,"columns":data["columns"]}),
        )
        .await?;
        let token = uuid::Uuid::new_v4().to_string();
        let count = data["rows"].as_array().ok_or("源表读取失败")?.len();
        let result =
            json!({"token":token,"count":count,"columns":original,"mapping":checked["mapping"]});
        // 行数据只保留在受限的内存快照中，前端只能提交单次令牌，不能替换目标或数据。
        data["keyColumns"] = checked["keyColumns"].clone();
        data["mapping"] = checked["mapping"].clone();
        data["table"] = json!(request.destination_table);
        eprintln!("[info] actor=local request={token} action=preview source={} destination={} rows={count}",crate::scope::root(&request.source),crate::scope::root(&request.destination));
        *slot = Some(Plan {
            token,
            request,
            created: Instant::now(),
            data,
        });
        Ok(result)
    }
    pub async fn apply(&self, token: &str, password: &str) -> Result<Value> {
        let _guard = self.bin.lock.try_lock().map_err(|_| BUSY)?;
        let mut slot = self.transfer.try_lock().map_err(|_| BUSY)?;
        let plan = slot
            .as_ref()
            .filter(|p| !p.expired() && p.token == token)
            .ok_or(EXPIRED)?;
        let (dst, known) = self.endpoint(&plan.request.destination)?;
        if password.trim().is_empty() || password != known {
            return Err("目标连接密码不正确，未执行传输".into());
        }
        let plan = slot.take().ok_or(EXPIRED)?;
        // 使用再次输入的密码建立新的目标连接，禁止失败自动重放。
        let owner = &plan.request.destination;
        let identity = format!("{owner}:{token}");
        let snap = crate::vault::Snapshot {
            name: plan.request.destination_table,
            value: Vec::new(),
            ttl: -1,
            edit: Some(json!({"kind":"transfer","data":plan.data})),
        };
        let payload = self.bin.vault.seal(&identity, &snap)?;
        self.db.stage(token, owner, &payload)?;
        let (id, stored) = self.db.read_copy(token)?;
        let checked = self.bin.vault.open(&identity, stored)?;
        if &id != owner || checked.edit != snap.edit {
            return Err("备份校验失败，已停止传输".into());
        }
        let result = jdbc_payload(self, &dst, password, "transfer_apply", plan.data).await?;
        self.db
            .mark_deleted(token)
            .map_err(|_| "已传输，核对记录待确认")?;
        Ok(result)
    }
    pub async fn reconcile(&self, item: &str) -> Result<Value> {
        let _guard = self.bin.lock.try_lock().map_err(|_| BUSY)?;
        let (id, stored) = self.db.read_copy(item)?;
        let mut edit = self
            .bin
            .vault
            .open(&format!("{id}:{item}"), stored)?
            .edit
            .ok_or("缺少传输记录")?;
        if edit["kind"] != "transfer" {
            return Err("不是传输记录".into());
        }
        let (dst, password) = self.endpoint(&id)?;
        jdbc_payload(
            self,
            &dst,
            &password,
            "transfer_verify",
            edit["data"].take(),
        )
        .await
    }
}
