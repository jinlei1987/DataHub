use super::*;
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::io::AsyncReadExt;

// 两端都必须是当前项目已验证的 SFTP 会话。只创建新文件，禁止跟随符号链接。
pub(super) async fn send(src: &SftpSession, dst: &SftpSession, r: &Request) -> Result<Value> {
    batch::directory(src, &r.remote).await?;
    batch::directory(dst, &r.destination).await?;
    let mut todo = VecDeque::new();
    for name in &r.names {
        operations::absent(dst, &batch::child(&r.destination, name)).await?;
        todo.push_back((name.clone(), 0));
    }
    let mut count = 0;
    let mut total = 0;
    while let Some((relative, depth)) = todo.pop_front() {
        if depth > 32 || count >= 10000 {
            return Err("超出层级或项目数限制".into());
        }
        let from = batch::child(&r.remote, &relative);
        let to = batch::child(&r.destination, &relative);
        let meta = src.symlink_metadata(&from).await.map_err(|_| FAILED)?;
        if !(meta.is_regular() || meta.is_dir())
            || src.canonicalize(&from).await.map_err(|_| FAILED)? != from
        {
            return Err("源路径已变化或不是普通文件、目录".into());
        }
        batch::directory(
            dst,
            to.rsplit_once('/')
                .map(|(dir, _)| if dir.is_empty() { "/" } else { dir })
                .ok_or(FAILED)?,
        )
        .await?;
        operations::absent(dst, &to).await?;
        if meta.is_dir() {
            let entries = src.read_dir(&from).await.map_err(|_| FAILED)?;
            for e in entries {
                let name = e.file_name();
                if !filename(&name) || name == ".opshub-trash" || todo.len() + count >= 10000 {
                    return Err("包含不支持的文件或超过一万项".into());
                }
                todo.push_back((format!("{relative}/{name}"), depth + 1));
            }
            dst.create_dir(&to).await.map_err(|_| EXISTS)?;
            dst.set_metadata(
                &to,
                FileAttributes {
                    permissions: Some(0o700),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| FAILED)?;
        } else {
            let size = meta.size.ok_or(FAILED)?;
            let tmp = format!("{to}.opshub-{}.part", uuid::Uuid::new_v4());
            let mut input = src.open(&from).await.map_err(|_| FAILED)?.take(size);
            let mut output = create(dst, &tmp).await?;
            let bytes = tokio::io::copy(&mut input, &mut output)
                .await
                .map_err(|_| FAILED)?;
            output.close().await.map_err(|_| FAILED)?;
            let after = src.symlink_metadata(&from).await.map_err(|_| FAILED)?;
            if bytes != size
                || after.size != Some(size)
                || after.mtime != meta.mtime
                || dst.symlink_metadata(&tmp).await.map_err(|_| FAILED)?.size != Some(size)
            {
                return Err("传输期间源文件或目标长度变化".into());
            }
            operations::absent(dst, &to).await?;
            dst.rename(&tmp, &to).await.map_err(|_| FAILED)?;
            total += size;
        }
        count += 1;
    }
    Ok(json!({"entries":count,"bytes":total}))
}
pub(super) async fn relay(links: &Links, id: &str, r: &Request) -> Result<Value> {
    let a = links.get(id)?;
    let b = links.get(&r.peer)?;
    if a.asset.id == b.asset.id
        || a.asset.project != b.asset.project
        || a.asset.host == b.asset.host && a.asset.port == b.asset.port
        || r.names.is_empty()
        || r.names.len() > 100
        || r.names
            .iter()
            .any(|n| !filename(n) || n == ".opshub-trash" || n.len() > 255)
        || [&r.remote, &r.destination].iter().any(|p| {
            !p.starts_with('/')
                || p.len() > 4096
                || p.chars().any(char::is_control)
                || p.split('/').any(|n| n == ".opshub-trash")
        })
    {
        return Err("请选择同一项目的不同服务器和有效目录".into());
    }
    let desc = format!(
        "{} · {} · {}@{}:{} {}\n→ {} · {} · {}@{}:{} {}\n{}\n不覆盖同名项，目录包含隐藏文件。",
        a.asset.env,
        a.asset.name,
        a.asset.user,
        a.asset.host,
        a.asset.port,
        r.remote,
        b.asset.env,
        b.asset.name,
        b.asset.user,
        b.asset.host,
        b.asset.port,
        r.destination,
        r.names.join("、")
    );
    if rfd::AsyncMessageDialog::new()
        .set_title("再次确认跨服务器传输")
        .set_description(desc)
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show()
        .await
        != rfd::MessageDialogResult::Ok
    {
        return Err("已取消".into());
    }
    if !Arc::ptr_eq(&a, &links.get(id)?) || !Arc::ptr_eq(&b, &links.get(&r.peer)?) {
        return Err("会话已变化".into());
    }
    let result = async {
        let src = open(&a.client).await?;
        let dst = open(&b.client).await?;
        let result = send(&src, &dst, r).await;
        let _ = src.close().await;
        let _ = dst.close().await;
        result
    }
    .await;
    crate::audit("sftp_relay_source", uuid(&a.asset.id)?, result.is_ok());
    crate::audit("sftp_relay_target", uuid(&b.asset.id)?, result.is_ok());
    result.map_err(|e| format!("{e}。目标可能保留已完成项和 .part 临时文件"))
}
