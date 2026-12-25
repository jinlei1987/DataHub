#[cfg(target_os = "macos")]
mod tianyue;
use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::PathBuf, sync::OnceLock, time::Duration};
type Result<T> = std::result::Result<T, String>;
pub const LOOPBACK: &str = "127.0.0.1";
const CLOSED: &str = "堡垒机转发已失效或未开启。请在堡垒机打开对应设备的服务，再重试连接。";
const AMBIGUOUS: &str = "堡垒机存在多个匹配会话。请编辑连接重新选择服务，或关闭多余会话后重试。";
pub static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();

// 持久化目标身份和会话指纹。转发端口只在发起请求时解析，绝不作为目标身份。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    source: String,
    gateway: String,
    asset: String,
    service: String,
    service_port: u16,
    pub(crate) target_id: String,
    session: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    binding: Binding,
    local_port: u16,
}
fn fingerprint(values: &[&str]) -> String {
    digest(&SHA256, values.join("\0").as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-:".contains(&c))
}
impl Binding {
    pub fn validate(&self, kind: &str) -> Result<()> {
        let key = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
        let protocol = self.service.to_ascii_lowercase();
        let matches = match kind {
            "ssh" => matches!(protocol.as_str(), "ssh" | "ssh2"),
            "postgres" => matches!(protocol.as_str(), "pg" | "postgres" | "postgresql"),
            "kingbase" => matches!(protocol.as_str(), "kingbase" | "kingbasees" | "kingbase8"),
            "dm" => matches!(protocol.as_str(), "dm" | "dm8" | "dameng"),
            "mongo" => matches!(protocol.as_str(), "mongo" | "mongodb"),
            "openai" | "ollama" => {
                matches!(protocol.as_str(), "http" | "https") || protocol == kind
            }
            _ => protocol == kind,
        };
        if !matches
            || !matches!(self.source.as_str(), "tianyue" | "generic")
            || !component(&self.asset)
            || !component(&self.gateway)
            || self.service_port == 0
            || !key(&self.target_id)
            || !key(&self.session)
        {
            return Err("请选择与当前类型一致的堡垒机服务".into());
        }
        Ok(())
    }
    pub fn same_target(&self, b: &Binding) -> bool {
        self.source == b.source
            && self.gateway == b.gateway
            && self.asset == b.asset
            && self.service == b.service
            && self.service_port == b.service_port
            && self.target_id == b.target_id
    }
    pub fn ssh_alias(&self) -> String {
        format!("HostKeyAlias=opshub-{}", self.target_id)
    }
    pub fn description(&self) -> String {
        format!(
            "堡垒机 {} · {} · {}:{}",
            self.gateway, self.asset, self.service, self.service_port
        )
    }
    fn select(&self, sessions: Vec<Session>) -> Result<u16> {
        let mut used = HashSet::new();
        if !sessions.iter().all(|s| used.insert(s.local_port)) {
            return Err(AMBIGUOUS.into());
        }
        let matches: Vec<_> = sessions
            .iter()
            .filter(|s| self.same_target(&s.binding))
            .collect();
        match matches.as_slice() {
            [] => Err(CLOSED.into()),
            [s] => Ok(s.local_port),
            _ => matches
                .iter()
                .find(|s| s.binding.session == self.session)
                .map(|s| s.local_port)
                .ok_or_else(|| AMBIGUOUS.into()),
        }
    }
    pub async fn resolve(&self, kind: &str) -> Result<u16> {
        self.validate(kind)?;
        self.select(load(&self.source).await?)
    }
}
pub fn same_target(a: &Option<Binding>, b: &Option<Binding>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same_target(b),
        _ => false,
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Mapping {
    gateway: String,
    asset: String,
    service: String,
    service_port: u16,
    asset_id: String,
    service_id: String,
    account_id: String,
    session_id: String,
    local_port: u16,
    pid: u32,
}
impl Mapping {
    fn session(self, source: &str) -> Option<Session> {
        if self.pid == 0
            || self.local_port == 0
            || self.service_port == 0
            || ![
                &self.asset,
                &self.service,
                &self.gateway,
                &self.account_id,
                &self.asset_id,
                &self.service_id,
                &self.session_id,
            ]
            .iter()
            .all(|s| component(s))
        {
            return None;
        }
        let target_id = fingerprint(&[
            source,
            &self.gateway,
            &self.asset,
            &self.service,
            &self.service_port.to_string(),
            &self.asset_id,
            &self.service_id,
            &self.account_id,
        ]);
        let session = fingerprint(&[
            &target_id,
            &self.pid.to_string(),
            &self.session_id,
            &self.local_port.to_string(),
        ]);
        Some(Session {
            binding: Binding {
                source: source.into(),
                asset: self.asset,
                gateway: self.gateway,
                service: self.service,
                service_port: self.service_port,
                target_id,
                session,
            },
            local_port: self.local_port,
        })
    }
}
async fn output(program: &str, args: &[&str]) -> Result<String> {
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let out = tokio::time::timeout(
        Duration::from_secs(3),
        cmd.args(args).kill_on_drop(true).output(),
    )
    .await
    .map_err(|_| CLOSED)?
    .map_err(|_| CLOSED)?;
    if !out.status.success() {
        return Err(CLOSED.into());
    }
    String::from_utf8(out.stdout).map_err(|_| CLOSED.into())
}
// 只查看已知客户端进程持有的 IPv4 回环监听，不建立探测连接。
#[cfg(target_os = "macos")]
async fn listeners(pid: u32) -> Result<HashSet<u16>> {
    let s = output(
        "/usr/sbin/lsof",
        &[
            "-nP",
            "-a",
            "-p",
            &pid.to_string(),
            "-iTCP@127.0.0.1",
            "-sTCP:LISTEN",
            "-Fn",
        ],
    )
    .await?;
    Ok(s.lines()
        .filter_map(|l| l.strip_prefix("n127.0.0.1:")?.parse().ok())
        .collect())
}
#[cfg(windows)]
async fn listeners(pid: u32) -> Result<HashSet<u16>> {
    let ps = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(CLOSED)?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let s=output(ps.to_str().ok_or(CLOSED)?,&["-NoProfile","-NonInteractive","-Command",&format!("(Get-NetTCPConnection -State Listen -LocalAddress 127.0.0.1 -OwningProcess {pid}).LocalPort")]).await?;
    Ok(s.lines().filter_map(|l| l.trim().parse().ok()).collect())
}
#[cfg(not(any(target_os = "macos", windows)))]
async fn listeners(_: u32) -> Result<HashSet<u16>> {
    Err(CLOSED.into())
}

async fn generic() -> Result<Vec<Session>> {
    let path = DIRECTORY.get().ok_or(CLOSED)?.join("bastion-sessions.json");
    let meta = fs::symlink_metadata(&path)
        .map_err(|_| "未找到本机实时映射 bastion-sessions.json，请先启动厂商会话适配器")?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return Err(CLOSED.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o022 != 0
            || meta.uid()
                != fs::metadata(DIRECTORY.get().ok_or(CLOSED)?)
                    .map_err(|_| CLOSED)?
                    .uid()
        {
            return Err(CLOSED.into());
        }
    }
    let snapshot = fs::read(&path).map_err(|_| CLOSED)?;
    let rows: Vec<Mapping> =
        serde_json::from_slice(&snapshot).map_err(|_| "堡垒机会话映射格式不正确")?;
    let mut sessions = vec![];
    let mut processes = std::collections::HashMap::new();
    for row in rows {
        if row.pid == 0 {
            return Err(CLOSED.into());
        }
        if let std::collections::hash_map::Entry::Vacant(e) = processes.entry(row.pid) {
            e.insert(listeners(row.pid).await?);
        }
        if processes[&row.pid].contains(&row.local_port) {
            sessions.push(row.session("generic").ok_or(CLOSED)?)
        }
    }
    if meta
        .modified()
        .ok()
        .and_then(|v| v.elapsed().ok())
        .is_none_or(|v| v > Duration::from_secs(10))
        || fs::read(path).map_err(|_| CLOSED)? != snapshot
    {
        return Err(CLOSED.into());
    }
    Ok(sessions)
}
async fn load(source: &str) -> Result<Vec<Session>> {
    let rows = tokio::time::timeout(Duration::from_secs(6), async {
        match source {
            #[cfg(target_os = "macos")]
            "tianyue" => tianyue::sessions().await,
            "generic" => generic().await,
            _ => Err("此平台暂不支持该堡垒机客户端，请使用通用实时映射".into()),
        }
    })
    .await
    .map_err(|_| CLOSED)??;
    if rows.is_empty() {
        return Err(CLOSED.into());
    }
    Ok(rows)
}
#[tauri::command]
pub async fn bastion_sessions(source: String, kind: String) -> Result<Vec<Session>> {
    let mut rows = load(&source).await?;
    rows.retain(|s| s.binding.validate(&kind).is_ok());
    if rows.is_empty() {
        return Err(CLOSED.into());
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example(asset: &str, account: &str, port: u16) -> Mapping {
        Mapping {
            gateway: "example.invalid".into(),
            asset: asset.into(),
            service: "MYSQL".into(),
            service_port: 3306,
            asset_id: "asset-1".into(),
            service_id: "service-1".into(),
            account_id: account.into(),
            session_id: format!("session-{port}"),
            pid: std::process::id(),
            local_port: port,
        }
    }
    #[test]
    fn match_identity_before_port() {
        let row = |host, account, port| example(host, account, port).session("generic").unwrap();
        let b = row("db", "1", 41000).binding;
        assert!(b.select(vec![]).is_err());
        assert!(b.select(vec![row("db", "2", 41000)]).is_err());
        assert!(b.select(vec![row("other", "1", 41000)]).is_err());
        assert!(b
            .select(vec![row("db", "1", 41001), row("db", "1", 41002)])
            .is_err());
        assert!(b
            .select(vec![row("db", "1", 41000), row("other", "1", 41000)])
            .is_err());
        assert_eq!(
            b.select(vec![row("db", "1", 41000), row("db", "1", 41001)])
                .unwrap(),
            41000
        );
        assert_eq!(
            b.select(vec![row("db", "1", 41001), row("other", "1", 41000)])
                .unwrap(),
            41001
        );
        assert!(b
            .select(vec![example("db", "1", 41000).session("tianyue").unwrap()])
            .is_err());
        let stored = serde_json::to_string(&b).unwrap();
        assert!(!stored.contains("41000") && !stored.contains("accountId"));
        let mut p = crate::model::Profile {
            kind: "mysql".into(),
            name: "test".into(),
            env: "dev".into(),
            host: LOOPBACK.into(),
            bastion: Some(b),
            ..Default::default()
        };
        assert!(p.validate().is_ok());
        p.port = 41000;
        assert!(p.validate().is_err());
        p.port = 0;
        p.host = "example.invalid".into();
        assert!(p.validate().is_err());
    }
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn local_mapping_rotation() {
        use std::net::TcpListener;
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        DIRECTORY.set(dir.clone()).unwrap();
        let path = dir.join("bastion-sessions.json");
        let write = |port, asset: &str| {
            let row = serde_json::json!([{"gateway":"example.invalid","asset":asset,"service":"MYSQL","servicePort":3306,"assetId":"asset-1","accountId":"1","serviceId":"service-1","localPort":port,"pid":std::process::id(),"sessionId":"temporary"}]);
            fs::write(&path, row.to_string()).unwrap();
        };
        let a = TcpListener::bind((LOOPBACK, 0)).unwrap();
        let b = TcpListener::bind((LOOPBACK, 0)).unwrap();
        let one = a.local_addr().unwrap().port();
        let two = b.local_addr().unwrap().port();
        write(one, "db");
        let target = generic().await.unwrap().pop().unwrap().binding;
        assert_eq!(target.resolve("mysql").await.unwrap(), one);
        write(one, "other");
        assert!(target.resolve("mysql").await.is_err());
        write(two, "db");
        assert_eq!(target.resolve("mysql").await.unwrap(), two);
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(30))
            .unwrap();
        assert!(target.resolve("mysql").await.is_err());
        drop(b);
        write(two, "db");
        assert!(target.resolve("mysql").await.is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
