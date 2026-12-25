use super::*;
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
const INVALID: &str = "仅支持安全相对路径的 ZIP、TAR 和 TAR.GZ 普通文件，最多 1000 项、32 MiB";
const MAX: u64 = 32 * LIMIT;
#[derive(Default)]
struct Tree {
    entries: BTreeMap<String, Option<Vec<u8>>>,
    size: u64,
}
impl Tree {
    fn push(&mut self, name: &str, dir: bool, src: impl Read) -> Result<()> {
        let path = name.trim_end_matches('/').trim_start_matches("./");
        if dir && (path.is_empty() && name.starts_with("./") || path == ".") {
            return Ok(());
        }
        if path.len() > 2048
            || path.split('/').count() > 32
            || path
                .split('/')
                .any(|s| !filename(s) || s == ".opshub-trash")
        {
            return Err(INVALID.into());
        }
        let mut prefix = String::new();
        for part in path.split('/') {
            if !prefix.is_empty() {
                prefix.push('/')
            }
            prefix.push_str(part);
            if self.entries.get(&prefix).is_some_and(Option::is_some) {
                return Err(INVALID.into());
            }
            self.entries.entry(prefix.clone()).or_default();
            if self.entries.len() > 1000 {
                return Err(INVALID.into());
            }
        }
        if !dir {
            let mut data = Vec::new();
            src.take(MAX - self.size + 1)
                .read_to_end(&mut data)
                .map_err(|_| INVALID)?;
            self.size += data.len() as u64;
            if self.size > MAX
                || self
                    .entries
                    .keys()
                    .any(|k| k.starts_with(&format!("{path}/")))
            {
                return Err(INVALID.into());
            }
            self.entries.insert(prefix, Some(data));
        }
        Ok(())
    }
    fn parse(bytes: Vec<u8>, name: &str) -> Result<Self> {
        let mut tree = Self::default();
        if name.ends_with(".zip") {
            let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
            if zip.len() > 1000 {
                return Err(INVALID.into());
            }
            for i in 0..zip.len() {
                let file = zip.by_index(i).map_err(|_| INVALID)?;
                if file.is_symlink()
                    || file
                        .unix_mode()
                        .is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000 | 0o040000))
                {
                    return Err(INVALID.into());
                }
                let path = file.name().map_err(|_| INVALID)?.into_owned();
                tree.push(&path, file.is_dir(), file)?;
            }
        } else {
            let reader: Box<dyn Read> = if name.ends_with(".tar") {
                Box::new(Cursor::new(bytes))
            } else {
                Box::new(flate2::read::MultiGzDecoder::new(Cursor::new(bytes)))
            };
            let mut archive = tar::Archive::new(reader.take(MAX + 4 * LIMIT));
            for (i, file) in archive.entries().map_err(|_| INVALID)?.enumerate() {
                let file = file.map_err(|_| INVALID)?;
                let ty = file.header().entry_type();
                if i >= 1000 || !(ty.is_dir() || ty.is_file()) {
                    return Err(INVALID.into());
                }
                let path =
                    String::from_utf8(file.path_bytes().into_owned()).map_err(|_| INVALID)?;
                tree.push(&path, ty.is_dir(), file)?;
            }
        }
        if tree.entries.is_empty() {
            return Err(INVALID.into());
        }
        Ok(tree)
    }
}
pub(super) async fn unpack(s: &SftpSession, req: &Request, dir: &str, path: &str) -> Result<Value> {
    if !filename(&req.destination) {
        return Err(INVALID.into());
    }
    let base = format!("{}/{}", dir.trim_end_matches('/'), req.destination);
    operations::absent(s, &base).await?;
    let mut data = Vec::new();
    s.open(path)
        .await
        .map_err(|_| FAILED)?
        .take(MAX + 1)
        .read_to_end(&mut data)
        .await
        .map_err(|_| FAILED)?;
    if data.len() as u64 > MAX {
        return Err(INVALID.into());
    }
    let name = req.name.to_lowercase();
    let tree = tokio::task::spawn_blocking(move || Tree::parse(data, &name))
        .await
        .map_err(|_| INVALID)??;
    s.create_dir(&base).await.map_err(|_| EXISTS)?;
    const PART: &str = "解压中断，目标目录可能含有部分文件，请核对";
    for (relative, content) in tree.entries {
        let target = format!("{base}/{relative}");
        let parent = target.rsplit_once('/').ok_or(PART)?.0;
        if s.canonicalize(parent).await.map_err(|_| PART)? != parent {
            return Err(PART.into());
        }
        if let Some(data) = content {
            let mut out = create(s, &target).await.map_err(|_| PART)?;
            out.write_all(&data).await.map_err(|_| PART)?;
            out.close().await.map_err(|_| PART)?;
        } else {
            s.create_dir(target).await.map_err(|_| PART)?;
        }
    }
    Ok(Value::Null)
}
#[test]
fn paths() {
    let mut tree = Tree::default();
    for name in ["/tmp/x", "../a", "x/../b", "C:/bad", "a//b", "./../test"] {
        assert!(tree.push(name, false, &b""[..]).is_err());
    }
    assert!(tree.push("./a/b", false, &b"ok"[..]).is_ok());
    assert!(tree.push("a/b/c", false, &b""[..]).is_err());
}
