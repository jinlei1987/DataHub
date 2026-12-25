use super::*;
use std::collections::VecDeque;

// 只返回命中路径和行号，既不回显匹配内容，也不拼接远端 shell。
pub(super) async fn find(s: &SftpSession, dir: &str, req: &Request) -> Result<Value> {
    let needle = req.text.trim().to_lowercase();
    if needle.is_empty() || needle.len() > 512 {
        return Err("请输入 1 至 512 字节的搜索词".into());
    }
    let mut pending = VecDeque::from([(dir.to_owned(), 0)]);
    let mut hits = vec![];
    let mut visited = 0;
    let mut skipped = 0;
    let mut bytes = 0;
    while let Some((base, depth)) = pending.pop_front() {
        if s.canonicalize(&base).await.ok().as_deref() != Some(&base) {
            skipped += 1;
            continue;
        }
        let Ok(files) = s.read_dir(&base).await else {
            skipped += 1;
            continue;
        };
        for file in files {
            visited += 1;
            if visited > 5000 || hits.len() >= 200 {
                return Ok(json!({"hits":hits,"skipped":skipped,"limited":true}));
            }
            let name = file.file_name();
            let meta = file.metadata();
            if !filename(&name) || !meta.is_dir() && !meta.is_regular() {
                continue;
            }
            let path = format!("{}/{}", base.trim_end_matches('/'), name);
            if meta.is_dir() {
                if depth < 12 && !matches!(name.as_str(), ".git" | "node_modules" | ".opshub-trash")
                {
                    pending.push_back((path.clone(), depth + 1));
                } else {
                    skipped += 1
                }
            }
            if req.mode == "content" {
                if meta.is_dir() {
                    continue;
                }
                let size = meta.size.unwrap_or(u64::MAX);
                if size > LIMIT
                    || bytes + size > 32 * LIMIT
                    || !s
                        .symlink_metadata(&path)
                        .await
                        .is_ok_and(|x| x.is_regular())
                {
                    skipped += 1;
                    continue;
                }
                bytes += size;
                let Ok((text, _)) = read_text(s, &path).await else {
                    skipped += 1;
                    continue;
                };
                if let Some(n) = text
                    .lines()
                    .position(|l| l.to_lowercase().contains(&needle))
                {
                    hits.push(json!({"remote":base,"name":name,"line":n+1}));
                }
            } else if name.to_lowercase().contains(&needle) {
                hits.push(json!({"remote":base,"name":name,"dir":meta.is_dir()}));
            }
        }
    }
    Ok(json!({"hits":hits,"skipped":skipped,"limited":false}))
}
