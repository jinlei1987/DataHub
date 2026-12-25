//! 每个项目独立随机主密钥。只有用户明确选择迁移时才读取旧系统凭据。
use crate::{credentials, repository::Repository};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM},
    pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    collections::HashMap,
    num::NonZeroU32,
    sync::{Mutex, OnceLock},
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, String>;
type Key = Zeroizing<[u8; 32]>;
const FAIL: &str = "无法验证项目加密数据，操作已停止";
const DB: &str = "dev.datahub.desktop";
const LEGACY: &str = "dev.datahub.recycle";
static LIVE: OnceLock<Locker> = OnceLock::new();
struct Locker {
    repo: Repository,
    keys: Mutex<HashMap<String, Key>>,
}

pub fn init(db: &Repository) -> Result<()> {
    LIVE.set(Locker::new(Repository(db.0.clone()))?)
        .map_err(|_| FAIL.into())
}
fn live() -> Result<&'static Locker> {
    LIVE.get().ok_or(FAIL.into())
}
fn scope(p: &str) -> &str {
    if p == "builtin:demo" {
        ""
    } else {
        p
    }
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| FAIL)?;
    Ok(bytes)
}
fn derive(password: &str, salt: &[u8]) -> Result<Key> {
    if password.chars().count() < 8
        || password.trim().is_empty()
        || password.len() > 1024
        || salt.len() != 16
    {
        return Err("项目密码至少 8 个字符，最多 1024 字节，不能全为空格".into());
    }
    let mut key = Zeroizing::new([0; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        salt,
        password.as_bytes(),
        key.as_mut(),
    );
    Ok(key)
}
fn cipher(key: &[u8]) -> Result<LessSafeKey> {
    Ok(LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, key).map_err(|_| FAIL)?,
    ))
}
pub fn seal(key: &[u8], aad: &str, plain: &[u8]) -> Result<Vec<u8>> {
    let nonce = random::<12>()?;
    let mut data = plain.to_vec();
    cipher(key)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad.as_bytes()),
            &mut data,
        )
        .map_err(|_| FAIL)?;
    data.extend_from_slice(&nonce);
    Ok(data)
}
pub fn open(key: &[u8], aad: &str, mut data: Vec<u8>) -> Result<Vec<u8>> {
    let split = data.len().checked_sub(12).ok_or(FAIL)?;
    let (payload, nonce) = data.split_at_mut(split);
    let size = cipher(key)?
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce).map_err(|_| FAIL)?,
            Aad::from(aad.as_bytes()),
            payload,
        )
        .map_err(|_| FAIL)?
        .len();
    data.truncate(size);
    Ok(data)
}
fn store(
    db: &Connection,
    p: &str,
    service: &str,
    id: &str,
    key: &[u8],
    value: &[u8],
) -> Result<()> {
    let aad = format!("opshub-secret-v1/{p}/{service}/{id}");
    let data = seal(key, &aad, value)?;
    db.execute("INSERT INTO dh_project_secret(project_id,service,reference,payload) VALUES(?1,?2,?3,?4)
    ON CONFLICT(project_id,service,reference) DO UPDATE SET payload=excluded.payload,deleted=0,user_deleted=0,updated_at=CURRENT_TIMESTAMP",params![p,service,id,data]).map_err(|_|FAIL)?;
    if Zeroizing::new(read(db, p, service, id, key)?).as_slice() != value {
        return Err(FAIL.into());
    }
    Ok(())
}
fn read(db: &Connection, p: &str, service: &str, id: &str, key: &[u8]) -> Result<Vec<u8>> {
    let data=db.query_row("SELECT payload FROM dh_project_secret WHERE project_id=?1 AND service=?2 AND reference=?3 AND deleted=0 AND user_deleted=0",params![p,service,id],|r|r.get(0)).optional().map_err(|_|FAIL)?.ok_or("需要重新认证")?;
    open(key, &format!("opshub-secret-v1/{p}/{service}/{id}"), data)
}
impl Locker {
    fn new(repo: Repository) -> Result<Self> {
        repo.open()?.execute_batch("CREATE TABLE IF NOT EXISTS dh_project_key(
    project_id TEXT PRIMARY KEY,salt BLOB NOT NULL,wrapped BLOB NOT NULL,
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,updated_at TEXT DEFAULT CURRENT_TIMESTAMP,deleted INTEGER DEFAULT 0,user_deleted INTEGER DEFAULT 0);
    CREATE TABLE IF NOT EXISTS dh_project_secret(
    project_id TEXT NOT NULL,service TEXT NOT NULL,reference TEXT NOT NULL,payload BLOB,
    created_at TEXT DEFAULT CURRENT_TIMESTAMP,updated_at TEXT DEFAULT CURRENT_TIMESTAMP,deleted INTEGER DEFAULT 0,user_deleted INTEGER DEFAULT 0,
    PRIMARY KEY(project_id,service,reference));").map_err(|_|FAIL)?;
        Ok(Self {
            repo,
            keys: Mutex::default(),
        })
    }
    fn key(&self, p: &str) -> Result<Key> {
        self.keys
            .lock()
            .map_err(|_| FAIL)?
            .get(p)
            .cloned()
            .ok_or_else(|| format!("PROJECT_LOCKED:{p}"))
    }
    fn access(
        &self,
        p: &str,
        password: &str,
        setup: bool,
        name: Option<&str>,
        migrate: bool,
    ) -> Result<usize> {
        let mut db = self.repo.open()?;
        let aad = format!("opshub-project-v1/{p}");
        if name.is_none() && !p.is_empty() {
            self.repo.require_existing(p)?;
        }
        let mut count = 0;
        let key = if setup {
            let salt = random::<16>()?;
            let wrapping = derive(password, &salt)?;
            let key = Zeroizing::new(random::<32>()?);
            let wrapped = seal(wrapping.as_ref(), &aad, key.as_ref())?;
            if Zeroizing::new(open(wrapping.as_ref(), &aad, wrapped.clone())?).as_slice()
                != key.as_ref()
            {
                return Err(FAIL.into());
            }
            let tx = db.transaction().map_err(|_| FAIL)?;
            if let Some(name) = name {
                tx.execute(
                    "INSERT INTO dh_ops_project(id,name) VALUES(?1,?2)",
                    params![p, name],
                )
                .map_err(|_| "名称重复或项目已失效")?;
            }
            tx.execute(
                "INSERT INTO dh_project_key(project_id,salt,wrapped) VALUES(?1,?2,?3)",
                params![p, salt, wrapped],
            )
            .map_err(|_| "项目已设置密码或无法写入，请重新打开")?;
            if migrate {
                count = import(&tx, p, key.as_ref(), credentials::get_generic_password)?;
            }
            tx.commit().map_err(|_| FAIL)?;
            key
        } else {
            let (salt,wrapped):(Vec<u8>,Vec<u8>)=db.query_row("SELECT salt,wrapped FROM dh_project_key WHERE project_id=?1 AND deleted=0 AND user_deleted=0",[p],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|FAIL)?;
            let raw = Zeroizing::new(
                open(derive(password, &salt)?.as_ref(), &aad, wrapped)
                    .map_err(|_| "项目密码错误或密钥已损坏")?,
            );
            let key: Key = Zeroizing::new(raw.as_slice().try_into().map_err(|_| FAIL)?);
            if migrate {
                let tx = db.transaction().map_err(|_| FAIL)?;
                count = import(&tx, p, key.as_ref(), credentials::get_generic_password)?;
                tx.commit().map_err(|_| FAIL)?;
            }
            key
        };
        self.keys.lock().map_err(|_| FAIL)?.insert(p.into(), key);
        Ok(count)
    }
}
fn import(
    db: &Connection,
    p: &str,
    key: &[u8],
    reader: impl Fn(&str, &str) -> std::result::Result<Vec<u8>, credentials::Error>,
) -> Result<usize> {
    let mut q=db.prepare("SELECT ?2,d.id FROM dh_connection d LEFT JOIN dh_ops_link l ON d.id=l.connection_id AND l.deleted=0 WHERE COALESCE(l.project_id,'')=?1 AND d.remembered=1 AND d.deleted=0 AND d.user_deleted=0
    UNION ALL SELECT CASE json_extract(profile,'$.kind') WHEN 'ssh' THEN 'dev.datahub.ssh' ELSE 'dev.datahub.models' END,key_ref FROM dh_ops_asset WHERE project_id=?1 AND key_ref<>'' AND deleted=0 AND user_deleted=0
    UNION ALL SELECT 'dev.datahub.recycle','master-v1'").map_err(|_|FAIL)?;
    let mut count = 0;
    for row in q
        .query_map(params![p, DB], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|_| FAIL)?
    {
        let (service, id) = row.map_err(|_| FAIL)?;
        // 已变更或明确取消记住的记录也不能被旧密码覆盖。
        if db.query_row("SELECT EXISTS(SELECT 1 FROM dh_project_secret WHERE project_id=?1 AND service=?2 AND reference=?3)",params![p,service,id],|r|r.get::<_,bool>(0)).map_err(|_|FAIL)?{continue}
        match reader(&service, &id) {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                store(db, p, &service, &id, key, &bytes)?;
                count += 1;
            }
            Err(credentials::Error::Missing) => continue,
            Err(_) => return Err("旧凭据读取未获授权，导入已回退。可取消勾选后重试".into()),
        }
    }
    Ok(count)
}
// 测试进程可同时运行多个独立夹具。桌面进程只有持有工作区租约的仓库。
pub fn managed(repo: &Repository) -> bool {
    #[cfg(test)]
    {
        LIVE.get().is_some_and(|l| l.repo.0 == repo.0)
    }
    #[cfg(not(test))]
    {
        let _ = repo;
        true
    }
}
pub fn guard(p: &str) -> Result<()> {
    live()?.key(scope(p)).map(|_| ())
}
pub fn create(p: &str, name: &str, password: String) -> Result<()> {
    live()?
        .access(p, &Zeroizing::new(password), true, Some(name), false)
        .map(|_| ())
}
pub fn put(db: &Connection, p: &str, service: &str, id: &str, value: &[u8]) -> Result<()> {
    let p = scope(p);
    store(db, p, service, id, live()?.key(p)?.as_ref(), value)
}
pub fn remove(db: &Connection, p: &str, service: &str, id: &str) -> Result<()> {
    guard(p)?;
    db.execute("UPDATE dh_project_secret SET payload=NULL,deleted=1,user_deleted=1,updated_at=CURRENT_TIMESTAMP WHERE project_id=?1 AND service=?2 AND reference=?3",params![scope(p),service,id]).map_err(|_|FAIL)?;
    Ok(())
}
pub fn get(p: &str, service: &str, id: &str) -> Result<Vec<u8>> {
    let p = scope(p);
    let locker = live()?;
    read(
        &locker.repo.open()?,
        p,
        service,
        id,
        locker.key(p)?.as_ref(),
    )
}
pub fn snapshot(identity: &str, legacy: bool) -> Result<Zeroizing<Vec<u8>>> {
    let l = live()?;
    let p = if let Some(p) = identity
        .strip_prefix("ssh-book-v1/")
        .or_else(|| identity.strip_prefix("opshub-workspace-v2/"))
        .or_else(|| identity.strip_prefix("opshub-archive-v2/"))
    {
        p.to_string()
    } else if let Some((id, _)) = identity.split_once(':') {
        l.repo.owner(crate::scope::root(id))?
    } else {
        String::new()
    };
    if legacy {
        get(&p, LEGACY, "master-v1").map(Zeroizing::new)
    } else {
        Ok(Zeroizing::new(l.key(&p)?.to_vec()))
    }
}
#[tauri::command]
pub fn project_status(project: String) -> Result<serde_json::Value> {
    let l = live()?;
    let p = scope(&project);
    if !p.is_empty() {
        l.repo.require_existing(p)?;
    }
    let configured: bool = l
        .repo
        .open()?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM dh_project_key WHERE project_id=?1)",
            [p],
            |r| r.get(0),
        )
        .map_err(|_| FAIL)?;
    Ok(serde_json::json!({"configured":configured,"unlocked":l.key(p).is_ok()}))
}
#[tauri::command]
pub async fn project_access(
    project: String,
    password: String,
    setup: bool,
    migrate: bool,
) -> Result<usize> {
    let password = Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || {
        let p = scope(&project);
        let result = live()?.access(p, &password, setup, None, migrate);
        crate::audit(
            if migrate {
                "project_import"
            } else if setup {
                "project_setup"
            } else {
                "project_unlock"
            },
            uuid::Uuid::parse_str(p).unwrap_or_default(),
            result.is_ok(),
        );
        result
    })
    .await
    .map_err(|_| FAIL)?
}
#[tauri::command]
pub fn project_lock(app: tauri::AppHandle) -> Result<()> {
    if !crate::workspace::can_leave() {
        return Err("已取消锁定".into());
    }
    // 进程重启同时清除终端、隧道、JDBC 子进程和 WebView 内的会话缓存。
    app.request_restart();
    Ok(())
}

#[cfg(test)]
pub fn unlock_fixture(p: &str) {
    live()
        .unwrap()
        .access(p, &uuid::Uuid::new_v4().to_string(), true, None, false)
        .unwrap();
}
pub fn unlocked() -> Result<Vec<String>> {
    Ok(live()?
        .keys
        .lock()
        .map_err(|_| FAIL)?
        .keys()
        .cloned()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn db(dir: &tempfile::TempDir) -> Locker {
        let r = Repository(dir.path().join("fixture.sqlite"));
        r.init().unwrap();
        r.init_ops().unwrap();
        Locker::new(r).unwrap()
    }
    #[test]
    fn restart_isolation_and_tamper() {
        let dir = tempfile::tempdir().unwrap();
        let pass = uuid::Uuid::new_v4().to_string();
        let l = db(&dir);
        assert!(l.access("", "short", true, None, false).is_err());
        l.access("", &pass, true, None, false).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        l.access(&id, &pass, true, Some("项目甲"), false).unwrap();
        let k = l.key("").unwrap();
        let other = l.key(&id).unwrap();
        assert!(k.as_ref() != other.as_ref());
        let c = l.repo.open().unwrap();
        let value = uuid::Uuid::new_v4().to_string();
        store(&c, "", DB, "x", k.as_ref(), value.as_bytes()).unwrap();
        assert!(read(&c, "", DB, "x", other.as_ref()).is_err());
        assert!(read(&c, &id, DB, "x", other.as_ref()).is_err());
        drop(l);
        let l = db(&dir);
        assert!(l.key("").is_err());
        assert!(l
            .access("", "wrong-project-password", false, None, false)
            .is_err());
        assert!(l.key("").is_err());
        assert!(l.access("", &pass, true, None, false).is_err());
        l.access("", &pass, false, None, false).unwrap();
        assert!(l.key(&id).is_err());
        assert!(read(&c, "", DB, "x", l.key("").unwrap().as_ref()).unwrap() == value.as_bytes());
        let bytes = std::fs::read(&l.repo.0).unwrap();
        for text in [&pass, &value] {
            assert!(!bytes.windows(text.len()).any(|s| s == text.as_bytes()));
        }
        c.execute("UPDATE dh_project_secret SET reference='y'", [])
            .unwrap();
        assert!(read(&c, "", DB, "y", k.as_ref()).is_err());
    }
    #[test]
    fn import_is_scoped_and_preserves_current_secret() {
        let d = tempfile::tempdir().unwrap();
        let l = db(&d);
        let mut db = l.repo.open().unwrap();
        db.execute_batch("INSERT INTO dh_connection(id,profile,remembered) VALUES('local','{}',1),('other','{}',1),('temporary','{}',0); INSERT INTO dh_ops_link(connection_id,project_id) VALUES('other','second');").unwrap();
        let k = random::<32>().unwrap();
        {
            let tx = db.transaction().unwrap();
            assert!(import(&tx, "", &k, |_, id| if id == "local" {
                Ok(vec![1])
            } else {
                Err(credentials::Error::Access)
            })
            .is_err());
        }
        assert!(read(&db, "", DB, "local", &k).is_err());
        assert_eq!(
            import(&db, "", &k, |_, id| {
                assert!(matches!(id, "local" | "master-v1"));
                Ok(vec![42; 32])
            })
            .unwrap(),
            2
        );
        assert_eq!(
            import(&db, "", &k, |_, _| panic!("不可再次读取旧凭据")).unwrap(),
            0
        );
        assert!(read(&db, "", DB, "local", &k).unwrap() == vec![42; 32]);
        assert!(read(&db, "", DB, "other", &k).is_err());
    }
}
