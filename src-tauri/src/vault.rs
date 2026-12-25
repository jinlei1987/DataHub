//! 副本沿用原有认证格式，旧密钥只从经用户确认导入的项目密文读取。
use crate::project_keys;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;
const FAIL: &str = "无法验证加密副本，请确认项目与旧密钥导入状态";
type Result<T> = std::result::Result<T, String>;

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit: Option<serde_json::Value>,
    pub name: String,
    pub value: Vec<u8>,
    pub ttl: i64,
}

#[derive(Default)]
pub struct Vault {
    #[cfg(test)]
    fixture: std::sync::OnceLock<Zeroizing<Vec<u8>>>,
}
impl Vault {
    #[cfg(test)]
    pub(crate) fn init_key(&self, raw: &[u8]) -> Result<()> {
        self.fixture
            .set(Zeroizing::new(raw.to_vec()))
            .map_err(|_| FAIL.into())
    }
    fn key(&self, identity: &str) -> Result<Zeroizing<Vec<u8>>> {
        #[cfg(test)]
        if let Some(k) = self.fixture.get() {
            return Ok(k.clone());
        }
        project_keys::snapshot(identity, false)
    }
    pub fn seal(&self, identity: &str, copy: &Snapshot) -> Result<Vec<u8>> {
        project_keys::seal(
            &self.key(identity)?,
            identity,
            &Zeroizing::new(serde_json::to_vec(copy).map_err(|_| FAIL)?),
        )
    }
    pub fn open(&self, identity: &str, data: Vec<u8>) -> Result<Snapshot> {
        let key = self.key(identity)?;
        let plain = project_keys::open(&key, identity, data.clone()).or_else(|_| {
            let old = project_keys::snapshot(identity, true).map_err(|_| FAIL.to_string())?;
            let aad = if identity.starts_with("opshub-archive-v2/") {
                "datahub-user-query-v1"
            } else if identity.starts_with("opshub-workspace-v2/") {
                "opshub-workspace-v1"
            } else {
                identity
            };
            project_keys::open(&old, aad, data)
        })?;
        serde_json::from_slice(&Zeroizing::new(plain)).map_err(|_| FAIL.into())
    }
}
