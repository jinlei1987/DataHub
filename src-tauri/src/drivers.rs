//! 自定义驱动由用户明确选择并确认。连接只保存摘要，不接收前端传入的文件路径。
use crate::{
    adapters::bridge,
    model::{Profile, JDBC},
    service::Service,
};
use ring::digest::{digest, SHA256};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager, State};
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;
const IO: &str = "驱动文件不可用，请检查本机文件和目录权限";
const BUSY: &str = "驱动正在使用，请稍后重试";
const MISSING: &str = "缺少所选驱动，请在驱动管理中导入对应 JAR";
const LIMIT: u64 = 64 * 1024 * 1024;
#[derive(Default)]
pub struct DriverStore {
    pub access: tokio::sync::RwLock<()>,
    drop: Mutex<Option<PathBuf>>,
    preview: Mutex<Option<Candidate>>,
}
struct Candidate {
    token: String,
    kind: String,
    file: PathBuf,
    id: String,
    info: Value,
    created: Instant,
}
pub struct Selected {
    pub file: PathBuf,
    pub class: Option<String>,
}
pub fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn validate_kind(kind: &str) -> Result<()> {
    if JDBC.contains(&kind) {
        Ok(())
    } else {
        Err("该数据库不使用 JDBC 驱动".into())
    }
}
fn bytes(file: &Path) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(file).map_err(|_| MISSING)?;
    if !m.is_file()
        || m.len() > LIMIT
        || m.len() == 0
        || !file
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("jar"))
    {
        return Err("请选择一个不超过 64 MiB 的独立 JAR 文件".into());
    }
    let mut data = Vec::new();
    fs::File::open(file)
        .map_err(|_| IO)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|_| IO)?;
    if data.len() as u64 != m.len() {
        return Err(IO.into());
    }
    Ok(data)
}
fn fingerprint(data: &[u8]) -> String {
    digest(&SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn save(path: &Path, data: &[u8]) -> Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension(Uuid::new_v4().to_string());
    let write = || -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    };
    write().map_err(|_| {
        let _ = fs::remove_file(tmp);
        IO.to_string()
    })
}
fn verify(file: &Path, id: &str) -> Result<Vec<u8>> {
    let data = bytes(file)?;
    if fingerprint(&data) != id {
        return Err("驱动内容已变化，已阻止加载，请重新核对".into());
    }
    Ok(data)
}
async fn metadata(root: &Path, file: &Path) -> Result<Value> {
    // 不传自定义类路径，也不向检查进程传入任何连接凭据。
    let request = json!({"action":"inspect","file":file.to_str().ok_or(IO)?});
    tokio::time::timeout(Duration::from_secs(10), bridge(root, None, request))
        .await
        .map_err(|_| "解析驱动超时")?
}
fn builtin(root: &Path, kind: &str) -> Result<PathBuf> {
    let files = fs::read_dir(root.join("drivers").join(kind)).map_err(|_| MISSING)?;
    let mut jars = files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|v| v == "jar"));
    let file = jars.next().ok_or(MISSING)?;
    if jars.next().is_some() {
        return Err("内置目录中存在多个驱动，请重新安装应用".into());
    }
    Ok(file)
}
fn info_file(folder: &Path, id: &str) -> Result<Value> {
    if !valid_id(id) {
        return Err(IO.into());
    }
    let v: Value =
        serde_json::from_slice(&fs::read(folder.join(format!("{id}.json"))).map_err(|_| MISSING)?)
            .map_err(|_| IO)?;
    if v["id"] != id || !v["driverClass"].is_string() {
        return Err(IO.into());
    }
    Ok(v)
}
fn default_id(folder: &Path) -> String {
    fs::read_to_string(folder.join("default"))
        .ok()
        .filter(|id| valid_id(id))
        .unwrap_or_default()
}
impl Service {
    fn folder(&self, kind: &str) -> Result<PathBuf> {
        validate_kind(kind)?;
        Ok(self.db.0.parent().ok_or(IO)?.join("drivers").join(kind))
    }
    pub fn resolve_driver(&self, p: &Profile) -> Result<Selected> {
        let folder = self.folder(&p.kind)?;
        if p.driver_id.is_empty() {
            return Ok(Selected {
                file: builtin(&self.root, &p.kind)?,
                class: None,
            });
        }
        let info = info_file(&folder, &p.driver_id)?;
        let file = folder.join(format!("{}.jar", p.driver_id));
        verify(&file, &p.driver_id)?;
        Ok(Selected {
            file,
            class: Some(info["driverClass"].as_str().ok_or(IO)?.to_owned()),
        })
    }
    pub(crate) async fn list_drivers(&self, kind: &str) -> Result<Value> {
        let folder = self.folder(kind)?;
        let mut items = vec![];
        if let Ok(file) = builtin(&self.root, kind) {
            let mut info = metadata(&self.root, &file).await?;
            info["id"] = json!("");
            items.push(info);
        }
        let _lease = self.drivers.access.read().await;
        let profiles = self.db.list()?;
        let default = default_id(&folder);
        if folder.exists() {
            for item in fs::read_dir(&folder).map_err(|_| IO)? {
                let path = item.map_err(|_| IO)?.path();
                if path.extension().is_none_or(|v| v != "json") {
                    continue;
                }
                let id = path.file_stem().and_then(|s| s.to_str()).ok_or(IO)?;
                if !valid_id(id) {
                    continue;
                }
                let mut info = info_file(&folder, id)?;
                info["inUse"] = json!(profiles
                    .iter()
                    .any(|p| p["profile"]["kind"] == kind && p["profile"]["driverId"] == id));
                info["missing"] = json!(!path.with_extension("jar").is_file());
                items.push(info);
            }
        }
        Ok(json!({"items":items,"defaultId":default}))
    }
    pub(crate) async fn inspect_driver(&self, kind: &str, file: PathBuf) -> Result<Value> {
        let folder = self.folder(kind)?;
        let id = fingerprint(&bytes(&file)?);
        if folder.join(format!("{id}.json")).exists() && folder.join(format!("{id}.jar")).exists() {
            return Err("此驱动已导入".into());
        }
        let mut info = metadata(&self.root, &file).await?;
        verify(&file, &id)?;
        info["id"] = json!(id);
        let token = Uuid::new_v4().to_string();
        let result =
            json!({"info":info,"file":file.file_name().and_then(|n|n.to_str()),"token":token});
        *self.drivers.preview.lock().unwrap() = Some(Candidate {
            token,
            kind: kind.into(),
            id,
            file,
            info,
            created: Instant::now(),
        });
        Ok(result)
    }
    pub(crate) async fn import_driver(&self, token: &str) -> Result<String> {
        let candidate = self
            .drivers
            .preview
            .lock()
            .unwrap()
            .take()
            .filter(|x| x.token == token && x.created.elapsed() < Duration::from_secs(300))
            .ok_or("导入确认已过期，请重新选择")?;
        let Candidate {
            kind,
            id,
            info,
            file,
            ..
        } = candidate;
        let folder = self.folder(&kind)?;
        let data = verify(&file, &id)?;
        let _lock = self.drivers.access.try_write().map_err(|_| BUSY)?;
        fs::create_dir_all(&folder).map_err(|_| IO)?;
        let dest = folder.join(format!("{id}.jar"));
        let marker = dest.with_extension("json");
        if dest.exists() && marker.exists() {
            return Err("此驱动已导入".into());
        }
        save(&dest, &data)?;
        let chosen = Selected {
            file: dest.clone(),
            class: Some(info["driverClass"].as_str().ok_or(IO)?.to_string()),
        };
        let check = probe(&self.root, &kind, &chosen)
            .await
            .and_then(|_| save(&marker, &serde_json::to_vec(&info).map_err(|_| IO)?));
        if let Err(err) = check {
            let _ = fs::remove_file(dest);
            return Err(err);
        }
        Ok(id)
    }
    pub(crate) fn change_driver(&self, kind: &str, id: &str, remove: bool) -> Result<()> {
        let folder = self.folder(kind)?;
        let _lock = self.drivers.access.try_write().map_err(|_| BUSY)?;
        if remove {
            info_file(&folder, id)?;
            if default_id(&folder) == id {
                return Err("请先更换默认驱动".into());
            }
            if self
                .db
                .list()?
                .iter()
                .any(|p| p["profile"]["kind"] == kind && p["profile"]["driverId"] == id)
            {
                return Err("已有连接使用此版本，不能移除".into());
            }
            let file = folder.join(format!("{id}.jar"));
            if file.exists() {
                fs::remove_file(&file).map_err(|_| IO)?
            }
            fs::remove_file(file.with_extension("json")).map_err(|_| IO)?;
        } else {
            // 空标识清除自定义默认项，未随包提供驱动的引擎也可以取消默认。
            if !id.is_empty() {
                info_file(&folder, id)?;
                verify(&folder.join(format!("{id}.jar")), id)?;
            }
            fs::create_dir_all(&folder).map_err(|_| IO)?;
            save(&folder.join("default"), id.as_bytes())?;
        }
        Ok(())
    }
}
async fn probe(root: &Path, kind: &str, driver: &Selected) -> Result<Value> {
    let req = json!({"action":"driver","driverClass":driver.class,"profile":{"kind":kind,"host":"localhost","port":1234,"database":"example","server":"instance"}});
    let response = tokio::time::timeout(
        Duration::from_secs(12),
        bridge(root, Some(&driver.file), req),
    )
    .await
    .map_err(|_| "驱动加载超时")?
    .map_err(|_| "加载失败，请检查驱动类型、依赖和 Java 17 兼容性")?;
    if !response["driver"].is_string() {
        return Err(IO.into());
    }
    Ok(response)
}

pub fn on_drop(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
        if let Some(svc) = window.try_state::<Service>() {
            *svc.drivers.drop.lock().unwrap() = if paths.len() == 1 {
                Some(paths[0].clone())
            } else {
                None
            };
            let _ = window.emit("driver-drop", ());
        }
    }
}
#[tauri::command]
pub async fn driver_list(kind: String, service: State<'_, Service>) -> Result<Value> {
    service.list_drivers(&kind).await
}
#[tauri::command]
pub async fn driver_inspect(
    kind: String,
    dropped: bool,
    service: State<'_, Service>,
) -> Result<Option<Value>> {
    validate_kind(&kind)?;
    let file = if dropped {
        service
            .drivers
            .drop
            .lock()
            .unwrap()
            .take()
            .ok_or("一次只能拖入一个 JAR 文件")?
    } else if let Some(f) = rfd::AsyncFileDialog::new()
        .add_filter("JDBC JAR", &["jar"])
        .pick_file()
        .await
    {
        f.path().to_owned()
    } else {
        return Ok(None);
    };
    service.inspect_driver(&kind, file).await.map(Some)
}
#[tauri::command]
pub async fn driver_import(token: String, service: State<'_, Service>) -> Result<String> {
    let r = service.import_driver(&token).await;
    crate::audit(
        "driver_import",
        Uuid::parse_str(&token).unwrap_or_default(),
        r.is_ok(),
    );
    r
}
#[tauri::command]
pub async fn driver_test(kind: String, id: String, service: State<'_, Service>) -> Result<Value> {
    let _lock = service.drivers.access.read().await;
    let p = Profile {
        kind,
        driver_id: id,
        ..Default::default()
    };
    let driver = service.resolve_driver(&p)?;
    probe(&service.root, &p.kind, &driver).await
}
#[tauri::command]
pub fn driver_default(kind: String, id: String, service: State<Service>) -> Result<()> {
    let r = service.change_driver(&kind, &id, false);
    crate::audit("driver_default", Uuid::new_v4(), r.is_ok());
    r
}
#[tauri::command]
pub fn driver_remove(kind: String, id: String, service: State<Service>) -> Result<()> {
    let r = service.change_driver(&kind, &id, true);
    crate::audit("driver_remove", Uuid::new_v4(), r.is_ok());
    r
}
