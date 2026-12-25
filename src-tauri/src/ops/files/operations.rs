use super::*;
use russh_sftp::{client::error::Error, protocol::StatusCode};
use std::io::{Read, Write};

pub(super) async fn absent(s: &SftpSession, path: &str) -> Result<()> {
    match s.symlink_metadata(path).await {
        Err(Error::Status(status)) if status.status_code == StatusCode::NoSuchFile => Ok(()),
        Ok(_) => Err(EXISTS.into()),
        _ => Err(FAILED.into()),
    }
}

// 只处理普通文件，不执行远端 shell，也不解释归档里的路径。
fn transform(action: String, bytes: Vec<u8>) -> Result<Vec<u8>> {
    if action == "gzip" {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(&bytes).map_err(|_| FAILED)?;
        return encoder.finish().map_err(|_| FAILED.into());
    }
    let mut decoded = Vec::new();
    flate2::read::MultiGzDecoder::new(&bytes[..])
        .take(32 * LIMIT + 1)
        .read_to_end(&mut decoded)
        .map_err(|_| "无法解压此 Gzip 文件")?;
    if decoded.len() as u64 > 32 * LIMIT {
        return Err("解压后超出 32 MiB 限制".into());
    }
    Ok(decoded)
}

pub(super) async fn run(s: &SftpSession, req: &Request, dir: &str, path: &str) -> Result<Value> {
    match req.action.as_str() {
        "mkdir" => {
            s.create_dir(path).await.map_err(|_| EXISTS)?;
            return Ok(Value::Null);
        }
        "new" => {
            create(s, path).await?.close().await.map_err(|_| FAILED)?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    let meta = s.symlink_metadata(path).await.map_err(|_| FAILED)?;
    if !meta.is_regular() && !meta.is_dir() {
        return Err(FAILED.into());
    }
    let target = if req.action == "move" {
        if !req.destination.starts_with('/')
            || req.destination.chars().any(char::is_control)
            || req.destination.len() > 4096
        {
            return Err("请输入远端绝对目录".into());
        }
        let folder = s.canonicalize(&req.destination).await.map_err(|_| FAILED)?;
        if !s
            .symlink_metadata(&folder)
            .await
            .map_err(|_| FAILED)?
            .is_dir()
        {
            return Err(FAILED.into());
        }
        format!("{}/{}", folder.trim_end_matches('/'), req.name)
    } else {
        if !filename(&req.destination) {
            return Err("目标名称无效".into());
        }
        format!("{}/{}", dir.trim_end_matches('/'), req.destination)
    };
    absent(s, &target).await?;
    if matches!(req.action.as_str(), "move" | "rename") {
        s.rename(path, &target).await.map_err(|_| FAILED)?;
        return Ok(Value::Null);
    }
    if !meta.is_regular() {
        return Err("请选择普通文件".into());
    }
    let mut from = s.open(path).await.map_err(|_| FAILED)?;
    let tmp = format!(
        "{}/.opshub-{}.part",
        dir.trim_end_matches('/'),
        uuid::Uuid::new_v4()
    );
    let mut to = create(s, &tmp).await?;
    let result = async {
        if req.action == "copy" {
            tokio::io::copy(&mut from, &mut to)
                .await
                .map_err(|_| FAILED)?;
        } else {
            let mut bytes = Vec::new();
            from.take(32 * LIMIT + 1)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| FAILED)?;
            if bytes.len() as u64 > 32 * LIMIT {
                return Err("压缩或解压仅支持 32 MiB 内的文件".to_string());
            }
            let action = req.action.clone();
            let bytes = tokio::task::spawn_blocking(move || transform(action, bytes))
                .await
                .map_err(|_| FAILED)??;
            to.write_all(&bytes).await.map_err(|_| FAILED)?;
        }
        to.close().await.map_err(|_| FAILED)?;
        absent(s, &target).await?;
        s.rename(&tmp, &target).await.map_err(|_| FAILED)?;
        Ok(Value::Null)
    }
    .await;
    if result.is_err() {
        let _ = s.remove_file(tmp).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore]
    async fn ssh_fixture_file_actions_and_large_editor() {
        let (a, secret, _) = crate::ops::managed::tests::fixture();
        let (client, _) = crate::ops::managed::connect(a, secret).await.unwrap();
        let s = open(&client).await.unwrap();
        let mut req = Request {
            action: "mkdir".into(),
            name: "config".into(),
            ..Default::default()
        };
        super::super::run(&s, &req).await.unwrap();
        req.action = "new".into();
        req.name = "test.conf".into();
        super::super::run(&s, &req).await.unwrap();
        assert!(super::super::run(&s, &req).await.is_err());
        req.version = read_text(&s, "/test.conf").await.unwrap().1;
        req.text = "key = value\r\n".repeat(100000);
        req.action = "save".into();
        super::super::run(&s, &req).await.unwrap();
        assert!(read_text(&s, "/test.conf").await.is_err());
        assert!(super::super::run(&s, &req).await.is_err());
        for (action, source, dest) in [
            ("copy", "test.conf", "second"),
            ("rename", "second", "backup"),
            ("move", "backup", "/config"),
            ("gzip", "test.conf", "test.gz"),
            ("gunzip", "test.gz", "unpacked"),
        ] {
            req.action = action.into();
            req.name = source.into();
            req.destination = dest.into();
            super::super::run(&s, &req).await.unwrap();
        }
        assert!(read_limited(&s, "/unpacked", EDIT_LIMIT).await.unwrap().0 == req.text);
        assert!(
            read_limited(&s, "/config/backup", EDIT_LIMIT)
                .await
                .unwrap()
                .0
                == req.text
        );
        req.action = "rename".into();
        req.destination = "../escape".into();
        assert!(super::super::run(&s, &req).await.is_err());
    }
}
