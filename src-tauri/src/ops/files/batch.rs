use super::*;
use operations::absent;
const BIN: &str = ".opshub-trash";
const BAD: &str = "路径已变化或操作不支持，请刷新目录";
pub(super) fn child(dir: &str, name: &str) -> String {
    format!("{}/{name}", dir.trim_end_matches('/'))
}
pub(super) async fn directory(s: &SftpSession, path: &str) -> Result<()> {
    if !path.starts_with('/')
        || path.len() > 4096
        || path.chars().any(char::is_control)
        || s.canonicalize(path).await.map_err(|_| BAD)? != path
        || !s.symlink_metadata(path).await.map_err(|_| BAD)?.is_dir()
    {
        return Err(BAD.into());
    }
    Ok(())
}
async fn recycle(s: &SftpSession, dir: &str, name: &str) -> Result<String> {
    let bin = child(dir, BIN);
    if absent(s, &bin).await.is_ok() {
        s.create_dir(&bin).await.map_err(|_| FAILED)?;
        s.set_metadata(
            &bin,
            FileAttributes {
                permissions: Some(0o700),
                ..Default::default()
            },
        )
        .await
        .map_err(|_| FAILED)?;
    }
    directory(s, &bin).await?;
    let mode = s
        .symlink_metadata(&bin)
        .await
        .map_err(|_| FAILED)?
        .permissions
        .ok_or(FAILED)?;
    if mode & 0o077 != 0 {
        return Err("远端回收目录权限过宽，请先核对 .opshub-trash 的所有者和权限".into());
    }
    let backup = child(&bin, &format!("{}--{name}", uuid::Uuid::new_v4()));
    s.rename(child(dir, name), &backup)
        .await
        .map_err(|_| FAILED)?;
    Ok(backup)
}
fn original(name: &str) -> Result<&str> {
    let (prefix, original) = name.split_once("--").ok_or(BAD)?;
    if uuid::Uuid::parse_str(prefix).is_err() || !filename(original) || original == BIN {
        return Err(BAD.into());
    }
    Ok(original)
}
async fn one(s: &SftpSession, req: &Request, dir: &str, name: &str) -> Result<()> {
    let source = child(dir, name);
    let meta = s.symlink_metadata(&source).await.map_err(|_| FAILED)?;
    if !meta.is_regular() && !meta.is_dir() {
        return Err(BAD.into());
    }
    if req.action == "trash" {
        return recycle(s, dir, name).await.map(|_| ());
    }
    let (folder, target_name) = if req.action == "restore" {
        let parent = dir.strip_suffix("/.opshub-trash").ok_or(BAD)?;
        (
            if parent.is_empty() { "/" } else { parent },
            original(name)?,
        )
    } else {
        (req.destination.as_str(), name)
    };
    directory(s, folder).await?;
    let target = child(folder, target_name);
    if target == source || folder == source || folder.starts_with(&(source.clone() + "/")) {
        return Err(BAD.into());
    }
    // 覆盖只允许普通文件，旧文件先移到目标目录的回收站。
    let mut backup = None;
    if absent(s, &target).await.is_err() {
        if !req.overwrite
            || req.action != "batchMove"
            || !meta.is_regular()
            || !s
                .symlink_metadata(&target)
                .await
                .map_err(|_| FAILED)?
                .is_regular()
        {
            return Err(EXISTS.into());
        }
        backup = Some(recycle(s, folder, target_name).await?);
    }
    if absent(s, &target).await.is_err() || s.rename(&source, &target).await.is_err() {
        if let Some(old) = backup {
            if absent(s, &target).await.is_err() || s.rename(old, &target).await.is_err() {
                return Err("移动失败，原目标在回收站，请人工恢复".into());
            }
        }
        return Err("移动失败，请检查权限和是否跨文件系统".into());
    }
    Ok(())
}
pub(super) async fn run(s: &SftpSession, req: &Request, dir: &str) -> Result<Value> {
    directory(s, dir).await?;
    let mut errors = Vec::new();
    for name in &req.names {
        if let Err(error) = one(s, req, dir, name).await {
            errors.push(json!({"name":name,"error":error}));
        }
    }
    Ok(json!({"errors":errors}))
}
pub(super) async fn confirm(live: &Live, req: &Request) -> Result<()> {
    let (title, dest) = match req.action.as_str() {
        "trash" => ("移入回收站", BIN),
        "restoreVersion" => ("恢复文件版本", "备份当前版本后写入"),
        "restore" => ("还原到原目录", "不覆盖同名文件"),
        "batchMove" => ("批量移动", req.destination.as_str()),
        "extract" => ("解压到新目录", req.destination.as_str()),
        _ => return Ok(()),
    };
    let names = if matches!(req.action.as_str(), "extract" | "restoreVersion") {
        std::slice::from_ref(&req.name)
    } else {
        req.names.as_slice()
    };
    if req.remote.is_empty()
        || names.is_empty()
        || names.len() > 100
        || names
            .iter()
            .any(|n| !filename(n) || n == BIN || n.len() > 255)
        || dest.is_empty()
        || dest.chars().any(char::is_control)
        || req.remote.chars().any(char::is_control)
        || req.remote.split('/').any(|v| v == BIN) && req.action != "restore"
        || req.destination.split('/').any(|v| v == BIN)
    {
        return Err(BAD.into());
    }
    let a = &live.asset;
    let overwrite = if req.action == "restoreVersion" {
        "已核对差异，保留当前内容的备份"
    } else if req.overwrite {
        "同名文件先移入目标回收站再替换"
    } else {
        "不覆盖"
    };
    let text = format!(
        "{} · {}@{}:{} · {}\n{} → {}\n{} 项 · {}\n{}",
        a.name,
        a.user,
        a.host,
        a.port,
        a.env,
        req.remote,
        dest,
        names.len(),
        overwrite,
        names.join("\n")
    );
    let ok = rfd::AsyncMessageDialog::new()
        .set_title(format!("再次确认{title}"))
        .set_description(text)
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show()
        .await;
    if ok != rfd::MessageDialogResult::Ok {
        return Err("已取消".into());
    }
    Ok(())
}
