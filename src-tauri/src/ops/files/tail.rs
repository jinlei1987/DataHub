use super::*;
use tokio::io::AsyncSeekExt;
fn digest(bytes: &[u8]) -> String {
    format!("{:?}", ring::digest::digest(&ring::digest::SHA256, bytes))
}
pub(super) async fn read(s: &SftpSession, path: &str, req: &Request) -> Result<Value> {
    // 每次重开，核对上次结束位置前的短片段，兼容截断和同名轮转。不向远端传 shell 命令。
    let mut file = s.open(path).await.map_err(|_| FAILED)?;
    let size = file
        .metadata()
        .await
        .map_err(|_| FAILED)?
        .size
        .ok_or(FAILED)?;
    let mut previous = Vec::new();
    let mut reset = true;
    if !req.version.is_empty() && req.offset <= size {
        let n = req.offset.min(256);
        file.seek(std::io::SeekFrom::Start(req.offset - n))
            .await
            .map_err(|_| FAILED)?;
        previous.resize(n as usize, 0);
        file.read_exact(&mut previous).await.map_err(|_| FAILED)?;
        reset = digest(&previous) != req.version;
    }
    let start = if reset {
        previous.clear();
        size.saturating_sub(65536)
    } else {
        req.offset
    };
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|_| FAILED)?;
    let mut data = Vec::new();
    file.take(65536)
        .read_to_end(&mut data)
        .await
        .map_err(|_| FAILED)?;
    if data.contains(&0) {
        return Err("请选择文本日志".into());
    }
    // 未完成的末行下次重新读取，避免分块时破坏 UTF-8 或拆开敏感行。
    let consumed = data
        .iter()
        .rposition(|v| *v == b'\n')
        .map_or(if data.len() == 65536 { data.len() } else { 0 }, |i| i + 1);
    let text = String::from_utf8_lossy(&data);
    let lines: Vec<_> = text
        .lines()
        .skip(usize::from(reset && start > 0 && consumed > 0))
        .collect();
    previous.extend_from_slice(&data[..consumed]);
    let hash = digest(&previous[previous.len().saturating_sub(256)..]);
    Ok(
        json!({"lines":&lines[lines.len().saturating_sub(500)..],"offset":start+consumed as u64,"version":hash,"partial":consumed<data.len(),"reset":reset}),
    )
}

// 历史页使用独立的字节边界，不能改变实时跟踪的 offset。
pub(super) async fn history(s: &SftpSession, path: &str, req: &Request) -> Result<Value> {
    let mut file = s.open(path).await.map_err(|_| FAILED)?;
    let mut data = Vec::new();
    let end;
    let start;
    if path.ends_with(".gz") {
        let mut compressed = Vec::new();
        file.take(8 * LIMIT + 1)
            .read_to_end(&mut compressed)
            .await
            .map_err(|_| FAILED)?;
        if compressed.len() as u64 > 8 * LIMIT {
            return Err("压缩文件超过 8 MiB".into());
        }
        let decoder = flate2::read::MultiGzDecoder::new(&compressed[..]);
        std::io::Read::read_to_end(&mut std::io::Read::take(decoder, 32 * LIMIT + 1), &mut data)
            .map_err(|_| "无法读取 Gzip 日志")?;
        if data.len() as u64 > 32 * LIMIT {
            return Err("日志展开超过 32 MiB".into());
        }
        end = if req.offset == 0 {
            data.len() as u64
        } else {
            req.offset
        };
        if end > data.len() as u64 {
            return Err("日志已变化".into());
        }
        start = end.saturating_sub(65536);
        data = data[start as usize..end as usize].to_vec();
    } else {
        let size = file
            .metadata()
            .await
            .map_err(|_| FAILED)?
            .size
            .ok_or(FAILED)?;
        end = if req.offset == 0 { size } else { req.offset };
        if end > size {
            return Err("日志已轮转，请重新读取".into());
        }
        start = end.saturating_sub(65536);
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|_| FAILED)?;
        data.resize((end - start) as usize, 0);
        file.read_exact(&mut data).await.map_err(|_| FAILED)?;
    }
    if data.contains(&0) {
        return Err("请选择文本日志".into());
    }
    let skip = if start == 0 {
        0
    } else {
        data.iter()
            .position(|b| *b == b'\n')
            .filter(|n| n + 1 < data.len())
            .map_or(0, |n| n + 1)
    };
    let text = String::from_utf8_lossy(&data[skip..]);
    Ok(json!({"before":start+skip as u64,"lines":text.lines().collect::<Vec<_>>() }))
}
