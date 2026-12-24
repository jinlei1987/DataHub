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
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Request {
    action: String,
    local: String,
    remote: String,
    name: String,
    text: String,
    version: String,
    mode: String,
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
        let size = file.metadata().await.ok().map(|m| m.len());
        rows.push(json!({"name":name,"dir":ty.is_dir(),"size":size}));
        if rows.len() > 10000 {
            return Err("目录超过一万项，请选择子目录".into());
        }
    }
    Ok(
        json!({"rows":rows,"path":input.local,"root":root.file_name().unwrap_or_default().to_string_lossy()}),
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
async fn read_text(s: &SftpSession, path: &str) -> Result<(String, String)> {
    let mut data = vec![];
    s.open(path)
        .await
        .map_err(|_| FAILED)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .await
        .map_err(|_| FAILED)?;
    if data.len() as u64 > LIMIT || data.contains(&0) {
        return Err("仅支持 1 MiB 内的 UTF-8 文本".into());
    }
    let version = format!("{:?}", ring::digest::digest(&ring::digest::SHA256, &data));
    Ok((
        String::from_utf8(data).map_err(|_| "非 UTF-8 文本")?,
        version,
    ))
}
async fn edit(s: &SftpSession, path: &str, req: &Request) -> Result<Value> {
    if req.text.len() as u64 > LIMIT || req.text.contains('\0') {
        return Err("内容超出文本编辑限制".into());
    }
    let (original, ver) = read_text(s, path).await?;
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
    if read_text(s, &backup).await?.1 != ver || read_text(s, path).await?.1 != ver {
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
    if read_text(s, path).await.map_err(|_| failure())?.0 != req.text {
        return Err(failure());
    }
    Ok(json!({"backup":backup}))
}
async fn run(s: &SftpSession, req: &Request, root: Option<PathBuf>) -> Result<Value> {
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
        let rows=s.read_dir(&dir).await.map_err(|_|FAILED)?.filter_map(|f|{
 let m=f.metadata();let name=f.file_name();
 if !filename(&name)||(!m.is_regular()&&!m.is_dir()){return None}
 Some(json!({"name":name,"dir":m.is_dir(),"size":m.size,"mode":m.permissions.map(|v|format!("{:03o}",v&0o777))}))
 }).take(10001).collect::<Vec<_>>();
        if rows.len() > 10000 {
            return Err("目录超过一万项，请输入子目录路径".into());
        }
        return Ok(json!({"rows":rows,"path":dir}));
    }
    if !filename(&req.name) {
        return Err("文件名无效".into());
    }
    let path = format!("{}/{}", dir.trim_end_matches('/'), req.name);
    if matches!(req.action.as_str(), "upload" | "download") {
        let local = local_path(&root.ok_or(LOCAL)?, &req.local)?.join(&req.name);
        if req.action == "upload" {
            if !fs::symlink_metadata(&local)
                .await
                .map_err(|_| LOCAL)?
                .is_file()
            {
                return Err(LOCAL.into());
            }
            let mut from = fs::File::open(local).await.map_err(|_| LOCAL)?;
            let mut to = create(s, &path).await?;
            let bytes = tokio::io::copy(&mut from, &mut to)
                .await
                .map_err(|_| "上传中断，远端可能保留部分文件")?;
            to.close().await.map_err(|_| FAILED)?;
            return Ok(json!({"bytes":bytes}));
        }
        if !s
            .symlink_metadata(&path)
            .await
            .map_err(|_| FAILED)?
            .is_regular()
        {
            return Err(FAILED.into());
        }
        let mut from = s.open(&path).await.map_err(|_| FAILED)?;
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut to = opts.open(local).await.map_err(|_| EXISTS)?;
        let bytes = tokio::io::copy(&mut from, &mut to)
            .await
            .map_err(|_| "下载中断，本地可能保留部分文件")?;
        to.flush().await.map_err(|_| LOCAL)?;
        return Ok(json!({"bytes":bytes}));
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
        "read" => {
            let (text, version) = read_text(s, &path).await?;
            Ok(json!({"text":text,"version":version}))
        }
        "save" => edit(s, &path, req).await,
        _ => Err("无效文件操作".into()),
    }
}
#[tauri::command]
pub async fn ssh_files(
    links: State<'_, Links>,
    session: String,
    request: Request,
) -> Result<Value> {
    let live = links.get(&session)?;
    if matches!(request.action.as_str(), "choose" | "local") {
        return local(&live, &request).await;
    }
    let action = match request.action.as_str() {
        "upload" => "sftp_upload",
        "download" => "sftp_download",
        "save" => "sftp_save",
        "chmod" => "sftp_chmod",
        "list" => "sftp_list",
        "read" => "sftp_read",
        _ => return Err(FAILED.into()),
    };
    let root = live.root.lock().map_err(|_| LOCAL)?.clone();
    let result = async {
        let s = timeout(Duration::from_secs(20), open(&live.client))
            .await
            .map_err(|_| FAILED)??;
        let result = run(&s, &request, root).await;
        let _ = s.close().await;
        result
    }
    .await;
    crate::audit(action, uuid(&live.asset.id)?, result.is_ok());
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
        run(&s, &req, Some(temp.clone())).await.unwrap();
        assert!(run(&s, &req, Some(temp.clone())).await.is_err());
        req.action = "list".into();
        assert!(run(&s, &req, None).await.unwrap()["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == name));
        req.action = "read".into();
        req.version = run(&s, &req, None).await.unwrap()["version"]
            .as_str()
            .unwrap()
            .into();
        req.action = "save".into();
        req.text = "更新".into();
        let res = run(&s, &req, None).await.unwrap();
        assert_eq!(
            read_text(&s, res["backup"].as_str().unwrap())
                .await
                .unwrap()
                .0,
            "原文"
        );
        assert!(run(&s, &req, None).await.is_err());
        req.action = "chmod".into();
        req.mode = "640".into();
        run(&s, &req, None).await.unwrap();
        req.action = "download".into();
        let dest = temp.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        run(&s, &req, Some(dest.clone())).await.unwrap();
        assert_eq!(std::fs::read_to_string(dest.join(name)).unwrap(), "更新");
    }
}
