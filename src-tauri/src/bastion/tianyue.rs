use super::*;
use std::{
    io::{Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::Path,
};

const BASE: &str = "/Applications/Bastion.app/Contents/bastion";
const LOG: &str = "var/log/bh_am_pfe_launcher/bh_am_pfe_launcher.log";
const MAX_LOG: u64 = 8 * 1024 * 1024;

// 启动器记录是 Python 字典文本。只取唯一、符合预期类型的映射字段，绝不执行文本或返回原始行。
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pattern = format!("'{key}': ");
    let (_, tail) = line.split_once(&pattern)?;
    if tail.contains(&pattern) {
        return None;
    }
    if let Some(s) = tail.strip_prefix('\'') {
        let (v, end) = s.split_once('\'')?;
        return (end.starts_with(',') && component(v)).then_some(v);
    }
    let v = tail.split([',', '}']).next()?;
    v.parse::<i64>().ok()?;
    Some(v)
}
fn mapping(line: &str, pid: u32, start: &str) -> Option<Mapping> {
    let stamp = line.get(..19)?;
    if stamp < start
        || !line.contains(" - bh_am_pfe_launcher.py - ")
        || !line.contains(" - INFO - ")
        || !line.ends_with("}]")
    {
        return None;
    }
    let get = |name| field(line, name);
    let proxy = get("proxy_uuid")?;
    let gateway = get("address")?;
    let asset_id = get("device_id")?;
    let service_id = get("service_id")?;
    Some(Mapping {
        gateway: gateway.into(),
        asset: get("device_addr")?.into(),
        service: get("service_name")?.into(),
        service_port: get("service_port")?.parse().ok()?,
        asset_id: format!("{proxy}:{asset_id}"),
        service_id: service_id.into(),
        account_id: get("account_id")?.into(),
        session_id: stamp.replace(' ', "T"),
        pid,
        local_port: get("localport")?.parse().ok()?,
    })
}
fn read_active(pid: u32, uid: u32, start: &str, ports: &HashSet<u16>) -> Result<Vec<Session>> {
    let path = Path::new(BASE).join(LOG);
    if path.canonicalize().ok().as_ref() != Some(&path) {
        return Err(CLOSED.into());
    }
    let mut file = fs::File::open(&path).map_err(|_| CLOSED)?;
    let meta = file.metadata().map_err(|_| CLOSED)?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o022 != 0 || meta.nlink() != 1 {
        return Err(CLOSED.into());
    }
    let offset = meta.len().saturating_sub(MAX_LOG);
    file.seek(SeekFrom::Start(offset)).map_err(|_| CLOSED)?;
    let mut bytes = Vec::new();
    file.take(MAX_LOG)
        .read_to_end(&mut bytes)
        .map_err(|_| CLOSED)?;
    let mut rows = vec![];
    let mut seen = HashSet::new();
    let mut lines = bytes.split(|&b| b == b'\n');
    if offset > 0 {
        lines.next();
    }
    for raw in lines.rev() {
        let Ok(line) = std::str::from_utf8(raw) else {
            continue;
        };
        if !line.contains("'localport': ") || !line.contains(" - bh_am_pfe_launcher.py - ") {
            continue;
        }
        let Some(port) = field(line, "localport").and_then(|s| s.parse::<u16>().ok()) else {
            continue;
        };
        // 端口复用时只认最近一次启动，即使新记录无效也不能退回旧目标。
        if !ports.contains(&port) || !seen.insert(port) {
            continue;
        }
        if let Some(row) = mapping(line, pid, start).and_then(|m| m.session("tianyue")) {
            rows.push(row)
        }
    }
    Ok(rows)
}
pub(super) async fn sessions() -> Result<Vec<Session>> {
    let user = output("/usr/bin/id", &["-un"]).await?;
    if !component(user.trim()) {
        return Err(CLOSED.into());
    }
    let uid = output("/usr/bin/id", &["-u"])
        .await?
        .trim()
        .parse::<u32>()
        .map_err(|_| CLOSED)?;
    let path = Path::new(BASE).join(format!("var/run/bh_am_pfe_tunnel-{}.pid", user.trim()));
    let meta = fs::symlink_metadata(&path).map_err(|_| CLOSED)?;
    if !meta.is_file() || meta.len() > 32 || meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return Err(CLOSED.into());
    }
    let pid = fs::read_to_string(&path)
        .map_err(|_| CLOSED)?
        .trim()
        .parse::<u32>()
        .map_err(|_| CLOSED)?;
    let check = output("/bin/ps", &["-p", &pid.to_string(), "-o", "uid=,comm="]).await?;
    if check.split_whitespace().collect::<Vec<_>>()
        != [uid.to_string(), format!("{BASE}/sbin/bh_am_pfe_tunnel")]
    {
        return Err(CLOSED.into());
    }
    let start = output(
        "/bin/date",
        &["-r", &meta.mtime().to_string(), "+%Y-%m-%d %H:%M:%S"],
    )
    .await?;
    let ports = listeners(pid).await?;
    let rows = tokio::task::spawn_blocking(move || read_active(pid, uid, start.trim(), &ports))
        .await
        .map_err(|_| CLOSED)??;
    if fs::metadata(path).map_err(|_| CLOSED)?.mtime() != meta.mtime() {
        return Err(CLOSED.into());
    }
    Ok(rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launcher_fields() {
        let line="2025-01-20 15:01:02,000 - 10 - bh_am_pfe_launcher.py - 187 - INFO - [{'device_addr': 'sample.invalid', 'device_id': 1, 'account_id': 4, 'proxy_uuid': 'proxy', 'address': 'gw.invalid', 'service_id': 2, 'service_name': 'MYSQL', 'service_port': 3306, 'localport': 50001}]";
        assert!(mapping(line, 10, "2025-01-21").is_none());
        assert!(mapping(
            &line.replace("'account_id': 4", "'device_id': 4"),
            10,
            "2025-01-19"
        )
        .is_none());
        let row = mapping(line, 10, "2025-01-19")
            .unwrap()
            .session("tianyue")
            .unwrap();
        assert!(row.binding.validate("mysql").is_ok());
        assert!(row.binding.validate("ssh").is_err());
        assert_eq!(row.local_port, 50001);
    }
    #[tokio::test]
    #[ignore = "只读核对本机天玥客户端会话，不连接目标"]
    async fn local_sessions() {
        let rows = sessions().await.unwrap();
        assert!(!rows.is_empty());
        for kind in ["mysql", "ssh"] {
            if let Some(row) = rows.iter().find(|v| v.binding.validate(kind).is_ok()) {
                assert_eq!(row.binding.resolve(kind).await.unwrap(), row.local_port);
                println!("verified {kind} session");
            }
        }
    }
}
