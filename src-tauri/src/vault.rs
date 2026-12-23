//! 回收副本仅在进程内解密，密钥由 macOS 钥匙串保管。
use ring::{
    aead::{self, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use security_framework::passwords::{get_generic_password, set_generic_password};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const STORE: &str = "dev.datahub.recycle";
const FAIL: &str = "无法验证回收副本或访问钥匙串，已停止操作";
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
pub struct Vault(OnceLock<LessSafeKey>);
impl Vault {
    fn key(&self) -> Result<&LessSafeKey> {
        if let Some(key) = self.0.get() {
            return Ok(key);
        }
        let raw = match get_generic_password(STORE, "master-v1") {
            Ok(bytes) => bytes,
            Err(err) if err.code() == -25300 => {
                let mut bytes = vec![0; 32];
                SystemRandom::new().fill(&mut bytes).map_err(|_| FAIL)?;
                set_generic_password(STORE, "master-v1", &bytes).map_err(|_| FAIL)?;
                bytes
            }
            Err(_) => return Err(FAIL.into()),
        };
        self.init_key(&raw)
    }
    pub(crate) fn init_key(&self, raw: &[u8]) -> Result<&LessSafeKey> {
        let key = UnboundKey::new(&aead::AES_256_GCM, raw).map_err(|_| FAIL)?;
        Ok(self.0.get_or_init(|| LessSafeKey::new(key)))
    }
    pub fn seal(&self, identity: &str, copy: &Snapshot) -> Result<Vec<u8>> {
        let mut nonce = [0; 12];
        SystemRandom::new().fill(&mut nonce).map_err(|_| FAIL)?;
        let mut data = serde_json::to_vec(copy).map_err(|_| FAIL)?;
        self.key()?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(identity.as_bytes()),
                &mut data,
            )
            .map_err(|_| FAIL)?;
        data.extend_from_slice(&nonce);
        Ok(data)
    }
    pub fn open(&self, identity: &str, mut data: Vec<u8>) -> Result<Snapshot> {
        let split = data.len().checked_sub(12).ok_or(FAIL)?;
        let (payload, nonce) = data.split_at_mut(split);
        let plain = self
            .key()?
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| FAIL)?,
                Aad::from(identity.as_bytes()),
                payload,
            )
            .map_err(|_| FAIL)?;
        serde_json::from_slice(plain).map_err(|_| FAIL.into())
    }
}
