mod archive;
mod batch;
mod operations;
mod relay;
mod search;
mod tail;
pub(crate) mod transfer;
use super::{
    managed::{Links, Live, Transport},
    uuid, Result,
};
use russh_sftp::{
    client::SftpSession,
    protocol::{FileAttributes, OpenFlags},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::{Component, Path, PathBuf},
    time::Duration,
};
use tauri::State;
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};
const FAILED: &str = "SFTP 操作失败，请检查路径、权限和服务端支持";
const LOCAL: &str = "本机路径不可用，请重新选择文件夹";
const EXISTS: &str = "目标文件已存在或不可写，未覆盖";
const LIMIT: u64 = 1024 * 1024;
const EDIT_LIMIT: u64 = 8 * LIMIT;
fn root_id(root: &Path) -> String {
    format!(
        "{:?}",
        ring::digest::digest(&ring::digest::SHA256, root.as_os_str().as_encoded_bytes())
    )
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Request {
    action: String,
    peer: String,
    local: String,
    remote: String,
    name: String,
    text: String,
    version: String,
    mode: String,
    destination: String,
    offset: u64,
    names: Vec<String>,
    overwrite: bool,
}
fn filename(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control)
}
fn local_path(root: &Path, relative: &str) -> Result<PathBuf> {
    if Path::new(relative)
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
        || relative.contains(['\\', ':'])
    {
        return Err(LOCAL.into());
    }
    let dir = root.join(relative).canonicalize().map_err(|_| LOCAL)?;
    if !dir.starts_with(root) || !dir.is_dir() {
        return Err(LOCAL.into());
    }
    Ok(dir)
}
async fn local(live: &Live, input: &Request) -> Result<Value> {
    if input.action == "choose" {
        let Some(file) = rfd::AsyncFileDialog::new()
            .set_title("选择本机传输目录")
            .pick_folder()
            .await
        else {
            return Ok(Value::Null);
        };
        let root = file.path().canonicalize().map_err(|_| LOCAL)?;
        *live.root.lock().map_err(|_| LOCAL)? = Some(root);
    }
    let root = live.root.lock().map_err(|_| LOCAL)?.clone().ok_or(LOCAL)?;
    let dir = local_path(&root, &input.local)?;
    let mut files = fs::read_dir(&dir).await.map_err(|_| LOCAL)?;
    let mut rows = vec![];
    while let Some(file) = files.next_entry().await.map_err(|_| LOCAL)? {
        let Ok(name) = file.file_name().into_string() else {
            continue;
        };
        if !filename(&name) {
            continue;
        }
        let Ok(ty) = file.file_type().await else {
            continue;
        };
        if !ty.is_file() && !ty.is_dir() {
            continue;
        }
        let meta = file.metadata().await.ok();
        let size = meta.as_ref().map(|m| m.len());
        let modified = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        rows.push(json!({"name":name,"dir":ty.is_dir(),"size":size,"modified":modified}));
        if rows.len() > 10000 {
            return Err("目录超过一万项，请选择子目录".into());
        }
    }
    Ok(
        json!({"rows":rows,"path":input.local,"rootId":root_id(&root),"root":root.file_name().unwrap_or_default().to_string_lossy()}),
    )
}
pub(super) async fn open(client: &Transport) -> Result<SftpSession> {
    let channel = client.channel_open_session().await.map_err(|_| FAILED)?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|_| FAILED)?;
    let sftp = SftpSession::new(channel.into_stream())
        .await
        .map_err(|_| FAILED)?;
    sftp.set_timeout(20);
    Ok(sftp)
}
async fn create(s: &SftpSession, path: &str) -> Result<russh_sftp::client::fs::File> {
    s.open_with_flags_and_attributes(
        path,
        OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE,
        FileAttributes {
            permissions: Some(0o600),
            ..Default::default()
        },
    )
    .await
    .map_err(|_| EXISTS.into())
}
pub(super) async fn read_text(s: &SftpSession, path: &str) -> Result<(String, String)> {
    read_limited(s, path, LIMIT).await
}
async fn read_limited(s: &SftpSession, path: &str, limit: u64) -> Result<(String, String)> {
    let mut data = vec![];
    s.open(path)
        .await
        .map_err(|_| FAILED)?
        .take(limit + 1)
        .read_to_end(&mut data)
        .await
        .map_err(|_| FAILED)?;
    if data.len() as u64 > limit || data.contains(&0) {
        return Err(format!("仅支持 {} MiB 内的 UTF-8 文本", limit / LIMIT));
    }
    let version = format!("{:?}", ring::digest::digest(&ring::digest::SHA256, &data));
    Ok((
        String::from_utf8(data).map_err(|_| "非 UTF-8 文本")?,
        version,
    ))
}
pub(super) async fn save_text(
    s: &SftpSession,
    path: &str,
    text: &str,
    version: &str,
) -> Result<Value> {
    edit(
        s,
        path,
        &Request {
            text: text.into(),
            version: version.into(),
            ..Default::default()
        },
        LIMIT,
    )
    .await
}
async fn edit(s: &SftpSession, path: &str, req: &Request, limit: u64) -> Result<Value> {
    if req.text.len() as u64 > limit || req.text.contains('\0') {
        return Err("内容超出文本编辑限制".into());
    }
    let (original, ver) = read_limited(s, path, limit).await?;
    if ver != req.version {
        return Err("远端内容已变化，请重新打开文件".into());
    }
    let backup = format!("{path}.opshub-{}.bak", uuid::Uuid::new_v4());
    let mut copy = create(s, &backup).await?;
    copy.write_all(original.as_bytes())
        .await
        .map_err(|_| "无法完成备份，未修改原文件")?;
    copy.close()
        .await
        .map_err(|_| "无法关闭备份，未修改原文件")?;
    if read_limited(s, &backup, limit).await?.1 != ver
        || read_limited(s, path, limit).await?.1 != ver
    {
        return Err("备份校验失败或原文件已变化，已取消保存".into());
    }
    // 保留原有所有者和权限。写入中断时保留可核对的同目录备份。
    let failure = || format!("写入未确认，请检查文件。原内容已备份至 {backup}");
    let mut file = s
        .open_with_flags(path, OpenFlags::WRITE)
        .await
        .map_err(|_| failure())?;
    file.set_metadata(FileAttributes {
        size: Some(0),
        ..Default::default()
    })
    .await
    .map_err(|_| failure())?;
    file.write_all(req.text.as_bytes())
        .await
        .map_err(|_| failure())?;
    file.close().await.map_err(|_| failure())?;
    if read_limited(s, path, limit).await.map_err(|_| failure())?.0 != req.text {
        return Err(failure());
    }
    Ok(json!({"backup":backup}))
}
async fn run(s: &SftpSession, req: &Request) -> Result<Value> {
    if req.remote.chars().any(char::is_control) || req.remote.len() > 4096 {
        return Err("远端路径无效".into());
    }
    let dir = s
        .canonicalize(if req.remote.is_empty() {
            "."
        } else {
            &req.remote
        })
        .await
        .map_err(|_| FAILED)?;
    if !dir.starts_with('/') {
        return Err(FAILED.into());
    }
    if req.action == "list" {
        let rows = s
            .read_dir(&dir)
            .await
            .map_err(|_| FAILED)?
            .filter_map(|f| {
                let m = f.metadata();
                let name = f.file_name();
                if !filename(&name) || (!m.is_regular() && !m.is_dir()) {
                    return None;
                }
                Some(json!({
                    "name":name,"dir":m.is_dir(),"size":m.size,"modified":m.mtime,
                    "mode":m.permissions.map(|v|format!("{:03o}",v&0o777))
                }))
            })
            .take(10001)
            .collect::<Vec<_>>();
        if rows.len() > 10000 {
            return Err("目录超过一万项，请输入子目录路径".into());
        }
        return Ok(json!({"rows":rows,"path":dir}));
    }
    if !req.remote.is_empty() && req.remote != dir {
        return Err("远端目录已变化，请刷新后重试".into());
    }
    if req.action == "search" {
        return search::find(s, &dir, req).await;
    }
    if matches!(req.action.as_str(), "batchMove" | "trash" | "restore") {
        return batch::run(s, req, &dir).await;
    }
    if !filename(&req.name) {
        return Err("文件名无效".into());
    }
    let path = format!("{}/{}", dir.trim_end_matches('/'), req.name);
    if matches!(
        req.action.as_str(),
        "mkdir" | "new" | "rename" | "move" | "copy" | "gzip" | "gunzip"
    ) {
        return operations::run(s, req, &dir, &path).await;
    }
    let meta = s.symlink_metadata(&path).await.map_err(|_| FAILED)?;
    if req.action == "chmod" && (meta.is_regular() || meta.is_dir()) {
        let mode = u32::from_str_radix(&req.mode, 8).map_err(|_| "权限必须是三位八进制数")?;
        if req.mode.len() != 3 || mode > 0o777 || req.mode.starts_with('+') {
            return Err("权限必须是三位八进制数".into());
        }
        s.set_metadata(
            &path,
            FileAttributes {
                permissions: Some(mode),
                ..Default::default()
            },
        )
        .await
        .map_err(|_| FAILED)?;
        return Ok(json!({"mode":req.mode}));
    }
    if !meta.is_regular() {
        return Err("请选择普通文件".into());
    }
    match req.action.as_str() {
        "extract" => archive::unpack(s, req, &dir, &path).await,
        "history" => tail::history(s, &path, req).await,
        "tail" => tail::read(s, &path, req).await,
        "read" => {
            let (text, version) = read_limited(s, &path, EDIT_LIMIT).await?;
            Ok(json!({"text":text,"version":version}))
        }
        "save" | "restoreVersion" => edit(s, &path, req, EDIT_LIMIT).await,
        _ => Err("无效文件操作".into()),
    }
}
#[tauri::command]
pub async fn ssh_files(
    links: State<'_, Links>,
    session: String,
    request: Request,
) -> Result<Value> {
    if request.action == "relay" {
        return relay::relay(&links, &session, &request).await;
    }
    let live = links.get(&session)?;
    if matches!(request.action.as_str(), "choose" | "local") {
        return local(&live, &request).await;
    }
    let action = match request.action.as_str() {
        "mkdir" => "sftp_mkdir",
        "new" => "sftp_new",
        "rename" => "sftp_rename",
        "move" => "sftp_move",
        "copy" => "sftp_copy",
        "gzip" => "sftp_gzip",
        "gunzip" => "sftp_gunzip",
        "save" => "sftp_save",
        "restoreVersion" => "sftp_restore_version",
        "chmod" => "sftp_chmod",
        "list" => "sftp_list",
        "read" => "sftp_read",
        "search" => "sftp_search",
        "history" => "sftp_history",
        "tail" => "sftp_tail",
        "batchMove" => "sftp_batch_move",
        "trash" => "sftp_trash",
        "restore" => "sftp_restore",
        "extract" => "sftp_extract",
        _ => return Err(FAILED.into()),
    };
    batch::confirm(&live, &request).await?;
    if !std::sync::Arc::ptr_eq(&live, &links.get(&session)?) {
        return Err("会话已变化".into());
    }
    let result = async {
        let s = timeout(Duration::from_secs(20), open(&live.client))
            .await
            .map_err(|_| FAILED)??;
        let result = if request.action == "search" || request.action == "history" {
            timeout(Duration::from_secs(45), run(&s, &request))
                .await
                .map_err(|_| "读取超时，请缩小目录范围")?
        } else if request.action == "tail" {
            timeout(Duration::from_secs(8), run(&s, &request))
                .await
                .map_err(|_| FAILED)?
        } else {
            run(&s, &request).await
        };
        let _ = s.close().await;
        result
    }
    .await;
    crate::audit(
        action,
        uuid(&live.asset.id)?,
        result
            .as_ref()
            .is_ok_and(|r| r["errors"].as_array().is_none_or(Vec::is_empty)),
    );
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traversal() {
        assert!(!filename("../secret"));
        assert!(!filename("C:other"));
        assert!(!filename(".."));
        assert!(!filename("a/b"));
        assert!(local_path(Path::new("."), "../x").is_err());
    }
    #[tokio::test]
    #[ignore]
    async fn ssh_fixture_files() {
        let (a, secret, dir) = super::super::managed::tests::fixture();
        let (handle, _) = super::super::managed::connect(a, secret).await.unwrap();
        let s = open(&handle).await.unwrap();
        let name = uuid::Uuid::new_v4().to_string();
        let temp = dir.join("local");
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(temp.join(&name), "原文").unwrap();
        let mut req = Request {
            action: "upload".into(),
            name: name.clone(),
            ..Default::default()
        };
        transfer::test_copy(&s, &temp, &name, true).await.unwrap();
        assert!(transfer::test_copy(&s, &temp, &name, true).await.is_err());
        req.action = "list".into();
        assert!(run(&s, &req).await.unwrap()["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == name));
        let mut extra = Request {
            remote: "/".into(),
            name: name.clone(),
            action: "search".into(),
            mode: "content".into(),
            text: "原文".into(),
            ..Default::default()
        };
        let found = run(&s, &extra).await.unwrap();
        assert!(found["hits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["name"] == name && h["line"] == 1));
        extra.action = "history".into();
        assert_eq!(run(&s, &extra).await.unwrap()["lines"], json!(["原文"]));
        extra.destination = format!("/{}", uuid::Uuid::new_v4());
        extra.names = vec![name.clone()];
        s.create_dir(&extra.destination).await.unwrap();
        let peer = open(&handle).await.unwrap();
        assert_eq!(relay::send(&s, &peer, &extra).await.unwrap()["entries"], 1);
        assert_eq!(
            read_text(&peer, &format!("{}/{}", extra.destination, name))
                .await
                .unwrap()
                .0,
            "原文"
        );
        assert!(relay::send(&s, &peer, &extra).await.is_err());
        peer.close().await.unwrap();
        req.action = "tail".into();
        assert_eq!(run(&s, &req).await.unwrap()["lines"], json!(["原文"]));
        req.action = "read".into();
        req.version = run(&s, &req).await.unwrap()["version"]
            .as_str()
            .unwrap()
            .into();
        req.action = "save".into();
        req.text = "更新".into();
        let res = run(&s, &req).await.unwrap();
        assert_eq!(
            read_text(&s, res["backup"].as_str().unwrap())
                .await
                .unwrap()
                .0,
            "原文"
        );
        assert!(run(&s, &req).await.is_err());
        req.action = "chmod".into();
        req.mode = "640".into();
        run(&s, &req).await.unwrap();
        req.action = "download".into();
        let dest = temp.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        transfer::test_copy(&s, &dest, &name, false).await.unwrap();
        assert_eq!(std::fs::read_to_string(dest.join(&name)).unwrap(), "更新");
        for file in ["plain.zip", "plain.tgz", "escape.zip"] {
            let target = format!("{file}-dir");
            let req = Request {
                action: "extract".into(),
                remote: "/".into(),
                name: file.into(),
                destination: target.clone(),
                ..Default::default()
            };
            let result = run(&s, &req).await;
            if file == "escape.zip" {
                assert!(result.is_err());
                assert!(s.open("/bad").await.is_err());
            } else {
                result.unwrap();
                assert_eq!(
                    read_text(&s, &format!("/{target}/folder/test.txt"))
                        .await
                        .unwrap()
                        .0,
                    "hello"
                );
                assert!(run(&s, &req).await.is_err());
            }
        }
        let mut log = Request {
            action: "tail".into(),
            name: name.clone(),
            ..Default::default()
        };
        let write = |data: &'static str| {
            let s = &s;
            let n = name.clone();
            async move {
                let mut file = s.create(n).await.unwrap();
                file.write_all(data.as_bytes()).await.unwrap();
                file.close().await.unwrap();
            }
        };
        write("a\nb\n").await;
        let first = run(&s, &log).await.unwrap();
        log.offset = first["offset"].as_u64().unwrap();
        log.version = first["version"].as_str().unwrap().into();
        assert_eq!(run(&s, &log).await.unwrap()["lines"], json!([]));
        write("a\nb\nc\n").await;
        assert_eq!(run(&s, &log).await.unwrap()["lines"], json!(["c"]));
        write("new\nlog\n").await;
        assert_eq!(run(&s, &log).await.unwrap()["reset"], true);
        let mut batch = Request {
            action: "trash".into(),
            remote: "/".into(),
            names: vec![name.clone()],
            ..Default::default()
        };
        assert_eq!(run(&s, &batch).await.unwrap()["errors"], json!([]));
        assert!(s.open(&name).await.is_err());
        let old = s
            .read_dir("/.opshub-trash")
            .await
            .unwrap()
            .find(|r| r.file_name().ends_with(&name))
            .unwrap()
            .file_name();
        batch.action = "restore".into();
        batch.remote = "/.opshub-trash".into();
        batch.names = vec![old];
        assert_eq!(run(&s, &batch).await.unwrap()["errors"], json!([]));
        assert!(s.open(&name).await.is_ok());
        let folder = format!("/move-{name}");
        s.create_dir(&folder).await.unwrap();
        s.create(format!("{folder}/{name}"))
            .await
            .unwrap()
            .close()
            .await
            .unwrap();
        batch.action = "batchMove".into();
        batch.remote = "/".into();
        batch.destination = folder.clone();
        batch.names = vec![name.clone()];
        assert_ne!(run(&s, &batch).await.unwrap()["errors"], json!([]));
        batch.overwrite = true;
        assert_eq!(run(&s, &batch).await.unwrap()["errors"], json!([]));
        assert_eq!(
            read_text(&s, &format!("{folder}/{name}")).await.unwrap().0,
            "new\nlog\n"
        );
    }
}
