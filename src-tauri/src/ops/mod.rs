mod docker;
pub(crate) mod files;
mod llm;
pub(crate) mod managed;
pub(crate) mod repository;
pub(crate) mod ssh;
pub(crate) mod tools;

use crate::{audit, credentials, service::Service};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub use ssh::Sessions;
use tauri::State;
use uuid::Uuid;
type Result<T> = std::result::Result<T, String>;
const STORE: &str = "dev.datahub.models";

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Asset {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bastion: Option<crate::bastion::Binding>,
    id: String,
    project: String,
    name: String,
    env: String,
    kind: String,
    host: String,
    port: u16,
    user: String,
    via: String,
    endpoint: String,
    provider: String,
    model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ssh: Option<managed::Options>,
    #[serde(skip)]
    key_ref: String,
}
impl Asset {
    fn public(&self) -> Value {
        let mut data = json!(self);
        data.as_object_mut().unwrap().remove("keyRef");
        data["hasKey"] = json!(!self.key_ref.is_empty());
        data
    }
    fn check(&self) -> Result<()> {
        valid_name(&self.name)?;
        if let Some(opts) = &self.ssh {
            if self.kind != "ssh" {
                return Err("资源类型与 SSH 参数不匹配".into());
            }
            opts.check()?;
        }
        if let Some(b) = &self.bastion {
            match self.kind.as_str() {
                "ssh" if self.host == crate::bastion::LOOPBACK && self.port == 0 => {
                    b.validate("ssh")?
                }
                "model" => {
                    let url = llm::url(self, false)?;
                    if url.host_str() != Some(crate::bastion::LOOPBACK)
                        || url.port().is_some()
                        || !self
                            .endpoint
                            .starts_with(&format!("{}://127.0.0.1/", url.scheme()))
                    {
                        return Err("堡垒机模型地址须使用本地自动转发".into());
                    }
                    b.validate(&self.provider)?;
                }
                _ => return Err("请检查堡垒机配置。Docker 经关联的 SSH 主机连接".into()),
            }
        }
        if !matches!(self.env.as_str(), "local" | "dev" | "prod") {
            return Err("环境无效".into());
        }
        let part = |s: &str| {
            !s.is_empty()
                && !s.starts_with('-')
                && s.len() <= 253
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        };
        if self.kind != "ssh" && (!self.host.is_empty() || !self.user.is_empty() || self.port != 0)
            || self.kind != "docker" && !self.via.is_empty()
            || self.kind != "model"
                && (!self.endpoint.is_empty()
                    || !self.provider.is_empty()
                    || !self.model.is_empty()
                    || self.ssh.is_none() && !self.key_ref.is_empty())
        {
            return Err("资源参数与类型不一致".into());
        }
        match self.kind.as_str() {
            "ssh"
                if part(&self.host)
                    && part(&self.user)
                    && (self.port != 0 || self.bastion.is_some()) =>
            {
                Ok(())
            }
            "docker" if self.via.is_empty() || Uuid::parse_str(&self.via).is_ok() => Ok(()),
            "model" if self.model.len() <= 160 && !self.model.chars().any(char::is_control) => {
                llm::url(self, false).map(|_| ())
            }
            _ => Err("请检查资源类型、主机、端口和用户名".into()),
        }
    }
}
fn valid_name(s: &str) -> Result<()> {
    if s.trim().is_empty()
        || s.trim() != s
        || s.chars().count() > 64
        || s.chars().any(char::is_control)
    {
        Err("请输入 1 至 64 字的名称".into())
    } else {
        Ok(())
    }
}
fn uuid(id: &str) -> Result<Uuid> {
    Uuid::parse_str(id).map_err(|_| "无效资源".into())
}
fn audited<T>(action: &str, id: Uuid, r: Result<T>) -> Result<T> {
    audit(action, id, r.is_ok());
    r
}

const DEMO_PROJECT: &str = "演示项目";

#[tauri::command]
pub fn project_save(service: State<Service>, id: String, name: String) -> Result<String> {
    valid_name(&name)?;
    if matches!(name.trim(), "未分组" | DEMO_PROJECT) {
        return Err("请使用其他项目名称".into());
    }
    let key = if id.is_empty() {
        Uuid::new_v4()
    } else {
        uuid(&id)?
    };
    audited(
        "project_save",
        key,
        service
            .db
            .save_project(&key.to_string(), &name, id.is_empty()),
    )?;
    Ok(key.to_string())
}
#[tauri::command]
pub fn project_link(service: State<Service>, connection: String, project: String) -> Result<()> {
    audited(
        "project_link",
        uuid(&connection)?,
        service.db.link_database(&connection, &project),
    )
}

#[tauri::command]
pub async fn asset_save(
    tested: State<'_, managed::Tested>,
    service: State<'_, Service>,
    mut asset: Asset,
    secret: String,
    forget: bool,
) -> Result<String> {
    let key = if asset.id.is_empty() {
        Uuid::new_v4()
    } else {
        uuid(&asset.id)?
    };
    let repo = crate::repository::Repository(service.db.0.clone());
    if asset.ssh.is_some() {
        audited(
            "ssh_verify",
            key,
            managed::prepare(&repo, &mut asset, &secret, forget, tested.take().as_ref()).await,
        )?;
    }
    let r = tauri::async_runtime::spawn_blocking(move || save(&repo, asset, key, &secret, forget))
        .await
        .map_err(|_| "保存资源失败")?;
    audited("asset_save", key, r)?;
    Ok(key.to_string())
}
fn save(
    repo: &crate::repository::Repository,
    mut asset: Asset,
    key: Uuid,
    secret: &str,
    forget: bool,
) -> Result<()> {
    // 引用只能从数据库内同一身份的旧记录恢复，取消记住时不能携带旧引用。
    asset.key_ref.clear();
    asset.check()?;
    if asset.ssh.is_none()
        && !secret.is_empty()
        && (asset.kind != "model"
            || forget
            || secret.len() > 2048
            || !secret.bytes().all(|v| v.is_ascii_graphic()))
    {
        return Err("API Key 格式无效".into());
    }
    if asset.ssh.is_none() && !secret.is_empty() && !llm::allow_key(&llm::url(&asset, false)?) {
        return Err("携带 API Key 的远程接口需使用 HTTPS".into());
    }
    let old = if asset.id.is_empty() {
        None
    } else {
        Some(repo.asset(&asset.id, &asset.kind)?)
    };
    let store = if asset.kind == "ssh" {
        managed::STORE
    } else {
        STORE
    };
    let remember = asset
        .ssh
        .as_ref()
        .map_or(asset.kind == "model", |o| o.remember);
    if asset.ssh.as_ref().is_some_and(|o| o.fingerprint.is_empty()) {
        return Err("请先验证 SSH 主机".into());
    }
    asset.id = key.to_string();
    if let Some(prev) = &old {
        if prev.project != asset.project || prev.env != asset.env {
            return Err("项目和环境不可直接更换，请新建资源".into());
        }
        if !prev.key_ref.is_empty() && !forget && secret.is_empty() && remember {
            if asset.kind == "ssh" && !managed::same_identity(prev, &asset) {
                return Err("SSH 目标或认证方式已变化，不能沿用旧凭据".into());
            }
            if !crate::bastion::same_target(&prev.bastion, &asset.bastion)
                || prev.endpoint != asset.endpoint
                || prev.provider != asset.provider
            {
                return Err("接口变化，请重新输入密钥或移除已存密钥".into());
            }
            asset.key_ref.clone_from(&prev.key_ref)
        }
    }
    // 先写入独立凭据，再切换数据库引用，避免保存失败时覆盖原密钥。
    if remember && !secret.is_empty() {
        asset.key_ref = Uuid::new_v4().to_string();
        credentials::set_generic_password(store, &asset.key_ref, secret.as_bytes())
            .map_err(|_| "无法保存系统凭据")?;
    }
    let result = repo.store_asset(&mut asset, old.as_ref());
    if result.is_err() && remember && !secret.is_empty() {
        let _ = credentials::delete_generic_password(store, &asset.key_ref);
    }
    result?;
    if let Some(prev) = old {
        if !prev.key_ref.is_empty() && prev.key_ref != asset.key_ref {
            credentials::delete_generic_password(store, &prev.key_ref)
                .map_err(|_| "配置已保存，但旧凭据未能清理，请检查系统凭据存储")?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn model_request(
    service: State<'_, Service>,
    id: String,
    model: String,
    messages: Vec<llm::Message>,
) -> Result<Value> {
    let asset = service.db.asset(&id, "model")?;
    let key = if asset.key_ref.is_empty() {
        String::new()
    } else {
        String::from_utf8(
            credentials::get_generic_password(STORE, &asset.key_ref)
                .map_err(|_| "无法读取 API Key，请编辑后重新保存")?,
        )
        .map_err(|_| "凭据格式无效")?
    };
    llm::request(&asset, &key, &model, &messages).await
}

#[tauri::command]
pub async fn docker_request(
    service: State<'_, Service>,
    id: String,
    action: String,
    container: String,
) -> Result<Value> {
    let a = service.db.asset(&id, "docker")?;
    let via = service.db.docker_host(&a)?;
    let target = via
        .as_ref()
        .map(|s| {
            s.bastion
                .as_ref()
                .map(|b| b.description())
                .unwrap_or_else(|| format!("{}@{}:{}", s.user, s.host, s.port))
        })
        .unwrap_or_else(|| "本机 Docker".into());
    let op = docker::operation(&action, &container)?;
    if let Some(verb) = op.change {
        let sure = rfd::AsyncMessageDialog::new()
            .set_title("确认容器操作")
            .set_description(format!(
                "确认{verb}容器？可能中断正在运行的服务。\n{} · {} · {}\n{}\n容器 ID  {}",
                service.db.project_name(&a.project)?,
                a.env,
                a.name,
                target,
                container
            ))
            .set_buttons(rfd::MessageButtons::OkCancelCustom(
                verb.into(),
                "取消".into(),
            ))
            .show()
            .await;
        if !matches!(sure,rfd::MessageDialogResult::Custom(ref text) if text==verb)
            && !matches!(sure, rfd::MessageDialogResult::Ok)
        {
            return Ok(json!({"cancelled":true}));
        }
    }
    let mut via = via;
    if let Some(host) = via.as_mut() {
        ssh::resolve(host).await?;
    }
    let r = docker::execute(via.as_ref(), &op).await;
    if op.change.is_some() {
        audit(
            &format!("docker_{action}_{}", &container[..12]),
            uuid(&id)?,
            r.is_ok(),
        );
    }
    r
}

#[cfg(test)]
mod tests;
