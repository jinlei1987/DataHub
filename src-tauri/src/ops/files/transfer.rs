//! 一个任务绑定一个已确认的顶层条目。队列和续传状态只活在本次应用进程内。
use super::*;
use crate::ops::{managed, Asset};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Instant,
};
use tauri::ipc::Channel;
use tokio::{
    io::{AsyncRead, AsyncSeekExt, AsyncWrite},
    sync::{watch, Semaphore, SemaphorePermit},
};

const STOP: &str = "传输已取消";
const CHANGED: &str = "文件或路径已变化，无法继续传输";
const DISCONNECTED: &str = "连接已断开，请重新连接原主机后重试";
const MAX: usize = 10000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    action: String,
    name: String,
    local: String,
    remote: String,
    root_id: String,
}
#[derive(Clone, Copy, PartialEq)]
enum Signal {
    Run,
    Pause,
    Cancel,
}

struct Job {
    host: Asset,
    signal: watch::Sender<Signal>,
    plan: tokio::sync::Mutex<Plan>,
}
pub struct Jobs {
    map: Mutex<HashMap<String, Arc<Job>>>,
    slots: Semaphore,
}
impl Default for Jobs {
    fn default() -> Self {
        Self {
            map: Mutex::default(),
            slots: Semaphore::new(2),
        }
    }
}
struct Progress<'a> {
    signal: watch::Receiver<Signal>,
    slots: &'a Semaphore,
    permit: Option<SemaphorePermit<'a>>,
    output: &'a Channel<Value>,
    session: Option<(&'a Links, &'a str)>,
    last: Instant,
}
impl Progress<'_> {
    async fn check(&mut self) -> Result<()> {
        loop {
            if let Some((links, id)) = self.session {
                if links.get(id).is_err() {
                    return Err(DISCONNECTED.into());
                }
            }
            let state = *self.signal.borrow_and_update();
            match state {
                Signal::Cancel => return Err(STOP.into()),
                Signal::Run if self.permit.is_some() => return Ok(()),
                Signal::Run => {
                    // 暂停任务不占并发名额，排队时也响应取消和暂停。
                    tokio::select! {
                        p=self.slots.acquire()=> self.permit=Some(p.map_err(|_|FAILED)?),
                        _=self.signal.changed()=>{}
                    }
                }
                Signal::Pause => {
                    self.permit = None;
                    let _ = timeout(Duration::from_secs(1), self.signal.changed()).await;
                }
            }
        }
    }
    fn send(&mut self, plan: &Plan, phase: &str, offset: u64, force: bool) {
        if !force && self.last.elapsed() < Duration::from_millis(160) {
            return;
        }
        self.last = Instant::now();
        let _ = self.output.send(json!({
            "phase":phase, "bytes":plan.bytes+offset, "total":plan.total,
            "completed":plan.done, "count":plan.items.len(),
            "current":plan.items.get(plan.done).map(|f| &f.name)
        }));
    }
}

#[tauri::command]
pub async fn ssh_transfer_control(jobs: State<'_, Jobs>, id: String, action: String) -> Result<()> {
    let mut map = jobs.map.lock().map_err(|_| FAILED)?;
    if action == "forget" && !map.contains_key(&id) {
        return Ok(());
    }
    let job = map.get(&id).ok_or("任务已结束")?;
    if action == "forget" {
        if job.plan.try_lock().is_err() {
            return Err("请先取消任务".into());
        }
        map.remove(&id);
        return Ok(());
    }
    let state = match action.as_str() {
        "pause" => Signal::Pause,
        "resume" => Signal::Run,
        "cancel" => Signal::Cancel,
        _ => return Err(FAILED.into()),
    };
    job.signal.send_if_modified(|old| {
        if *old == Signal::Cancel {
            return false;
        }
        *old = state;
        true
    });
    Ok(())
}

#[tauri::command]
pub async fn ssh_transfer(
    links: State<'_, Links>,
    jobs: State<'_, Jobs>,
    session: String,
    id: String,
    request: Option<Selection>,
    output: Channel<Value>,
) -> Result<Value> {
    uuid(&id)?;
    let live = links.get(&session)?;
    let target = uuid(&live.asset.id)?;
    let job = {
        let mut map = jobs.map.lock().map_err(|_| FAILED)?;
        if let Some(req) = request {
            if map.len() >= 256 || map.contains_key(&id) {
                return Err("任务重复或队列已满，请清理已失败任务".into());
            }
            let root = live.root.lock().map_err(|_| LOCAL)?.clone().ok_or(LOCAL)?;
            if root_id(&root) != req.root_id
                || !filename(&req.name)
                || !req.remote.starts_with('/')
                || req.remote.len() > 4096
                || req.remote.chars().any(char::is_control)
                || !matches!(req.action.as_str(), "upload" | "download")
            {
                return Err("请选择有效的传输目录和文件".into());
            }
            let local = local_path(&root, &req.local)?;
            let plan = Plan::new(local, req.remote, req.name, req.action == "upload");
            let job = Arc::new(Job {
                host: live.asset.clone(),
                signal: watch::channel(Signal::Run).0,
                plan: plan.into(),
            });
            map.insert(id.clone(), job.clone());
            job
        } else {
            let job = map.get(&id).ok_or("任务已过期，请重新选择文件")?.clone();
            if !managed::reusable(&job.host, &live.asset) {
                return Err("主机或凭据已变化，不能继续原任务".into());
            }
            job
        }
    };
    let mut plan = job.plan.try_lock().map_err(|_| "任务正在执行")?;
    let mut progress = Progress {
        signal: job.signal.subscribe(),
        slots: &jobs.slots,
        permit: None,
        output: &output,
        session: Some((&links, &session)),
        last: Instant::now(),
    };
    let result = async {
        progress.check().await?;
        progress.send(&plan, "scanning", 0, true);
        let s = timeout(Duration::from_secs(20), open(&live.client))
            .await
            .map_err(|_| FAILED)??;
        let result = plan.run(&s, &mut progress).await;
        if result.as_ref().is_err_and(|e| e == STOP) {
            plan.cleanup(&s).await;
        }
        let _ = s.close().await;
        result
    }
    .await;
    let cancelled = result.as_ref().is_err_and(|e| e == STOP);
    if result.is_ok() || cancelled {
        jobs.map.lock().map_err(|_| FAILED)?.remove(&id);
    }
    crate::audit(
        if plan.upload {
            "sftp_upload"
        } else {
            "sftp_download"
        },
        target,
        result.is_ok(),
    );
    if let Err(error) = result {
        if !cancelled {
            if let Some(temp) = &plan.partial {
                return Err(format!("{error}。暂存文件 {temp}，重试时将校验断点"));
            }
            return Err(error);
        }
    }
    Ok(json!({"bytes":plan.bytes,"cancelled":cancelled,"completed":plan.done}))
}

#[derive(PartialEq, Clone)]
struct Item {
    name: String,
    dir: bool,
    size: u64,
    modified: Option<u64>,
}
struct Plan {
    local: PathBuf,
    remote: String,
    name: String,
    upload: bool,
    items: Vec<Item>,
    total: u64,
    done: usize,
    bytes: u64,
    partial: Option<String>,
}

impl Plan {
    fn new(local: PathBuf, remote: String, name: String, upload: bool) -> Self {
        Self {
            local,
            remote,
            name,
            upload,
            items: Vec::new(),
            total: 0,
            done: 0,
            bytes: 0,
            partial: None,
        }
    }
    fn path(&self, name: &str) -> String {
        format!("{}/{}", self.remote.trim_end_matches('/'), name)
    }
    // 重新校验父目录，防止暂停期间目录被替换成指向其他位置的链接。
    async fn parents(&self, s: &SftpSession, name: &str) -> Result<()> {
        let parent = name.rsplit_once('/').map_or("", |(p, _)| p);
        let local = self.local.join(parent);
        let remote = if parent.is_empty() {
            self.remote.clone()
        } else {
            self.path(parent)
        };
        if fs::canonicalize(&local).await.map_err(|_| LOCAL)? != local
            || s.canonicalize(&remote).await.map_err(|_| FAILED)? != remote
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    async fn inspect(&self, s: &SftpSession, name: &str) -> Result<Item> {
        let (dir, file, size, modified) = if self.upload {
            let m = fs::symlink_metadata(self.local.join(name))
                .await
                .map_err(|_| LOCAL)?;
            (
                m.is_dir(),
                m.is_file(),
                m.len(),
                m.modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as u64),
            )
        } else {
            let m = s
                .symlink_metadata(self.path(name))
                .await
                .map_err(|_| FAILED)?;
            (
                m.is_dir(),
                m.is_regular(),
                m.size.unwrap_or(0),
                m.mtime.map(u64::from),
            )
        };
        if !dir && !file {
            return Err("包含符号链接或特殊文件，请改选普通文件或目录".into());
        }
        Ok(Item {
            name: name.to_owned(),
            dir,
            size: if dir { 0 } else { size },
            modified,
        })
    }
    async fn scan(&mut self, s: &SftpSession, p: &mut Progress<'_>) -> Result<()> {
        let mut queue = VecDeque::from([self.name.clone()]);
        let mut items = Vec::new();
        let mut total = 0u64;
        while let Some(name) = queue.pop_front() {
            p.check().await?;
            let item = self.inspect(s, &name).await?;
            if item.dir {
                let mut push = |child: &str| -> Result<()> {
                    if items.len() + queue.len() + 1 >= MAX || name.len() + child.len() > 4095 {
                        return Err("目录超过一万项或路径过长，请分批传输".into());
                    }
                    if !filename(child) {
                        return Err("目录中存在不支持的文件名".into());
                    }
                    queue.push_back(format!("{name}/{child}"));
                    Ok(())
                };
                if self.upload {
                    let mut children = fs::read_dir(self.local.join(&name))
                        .await
                        .map_err(|_| LOCAL)?;
                    while let Some(f) = children.next_entry().await.map_err(|_| LOCAL)? {
                        push(f.file_name().to_str().ok_or(LOCAL)?)?;
                    }
                } else {
                    for f in s.read_dir(self.path(&name)).await.map_err(|_| FAILED)? {
                        push(&f.file_name())?;
                    }
                }
            }
            total = total.checked_add(item.size).ok_or(FAILED)?;
            items.push(item);
        }
        self.items = items;
        self.total = total;
        Ok(())
    }
    async fn run(&mut self, s: &SftpSession, p: &mut Progress<'_>) -> Result<()> {
        self.parents(s, &self.name).await?;
        if self.items.is_empty() {
            self.scan(s, p).await?;
        }
        p.send(self, "running", 0, true);
        while let Some(item) = self.items.get(self.done).cloned() {
            p.check().await?;
            self.parents(s, &item.name).await?;
            if self.inspect(s, &item.name).await? != item {
                return Err(CHANGED.into());
            }
            let remote = self.path(&item.name);
            let local = self.local.join(&item.name);
            if item.dir {
                if self.upload {
                    s.create_dir(remote).await.map_err(|_| EXISTS)?;
                } else {
                    fs::create_dir(local).await.map_err(|_| EXISTS)?;
                }
            } else {
                self.file(s, &item, p).await?;
                self.partial = None;
            }
            self.done += 1;
            self.bytes += item.size;
            p.send(self, "running", 0, false);
        }
        Ok(())
    }
    async fn cleanup(&self, s: &SftpSession) {
        if let Some(name) = &self.partial {
            if self.parents(s, name).await.is_err() {
                return;
            }
            if self.upload {
                let _ = s.remove_file(self.path(name)).await;
            } else {
                let _ = fs::remove_file(self.local.join(name)).await;
            }
        }
    }
}

impl Plan {
    async fn file(&mut self, s: &SftpSession, item: &Item, p: &mut Progress<'_>) -> Result<()> {
        let remote = self.path(&item.name);
        let local = self.local.join(&item.name);
        let parent = item
            .name
            .rsplit_once('/')
            .map_or(String::new(), |(p, _)| format!("{p}/"));
        let temp = self
            .partial
            .clone()
            .unwrap_or_else(|| format!("{parent}.opshub-{}.part", uuid::Uuid::new_v4()));
        if self.upload {
            operations::absent(s, &remote).await?;
            let mut input = fs::File::open(&local).await.map_err(|_| LOCAL)?;
            let tmp = self.path(&temp);
            let (mut output, offset) = if self.partial.is_some() {
                let meta = s.symlink_metadata(&tmp).await.map_err(|_| CHANGED)?;
                if !meta.is_regular() {
                    return Err(CHANGED.into());
                }
                let offset = meta.size.ok_or(CHANGED)?;
                let prefix = s.open(&tmp).await.map_err(|_| FAILED)?;
                self.verify(&mut input, prefix, offset, item.size, p)
                    .await?;
                let mut out = s
                    .open_with_flags(&tmp, OpenFlags::WRITE)
                    .await
                    .map_err(|_| FAILED)?;
                out.seek(std::io::SeekFrom::Start(offset))
                    .await
                    .map_err(|_| FAILED)?;
                (out, offset)
            } else {
                let out = create(s, &tmp).await?;
                self.partial = Some(temp);
                (out, 0)
            };
            self.stream(&mut input, &mut output, offset, item.size, p)
                .await?;
            output.close().await.map_err(|_| FAILED)?;
            p.check().await?;
            self.parents(s, &item.name).await?;
            if s.symlink_metadata(&tmp).await.map_err(|_| FAILED)?.size != Some(item.size)
                || self.inspect(s, &item.name).await? != *item
            {
                return Err(CHANGED.into());
            }
            operations::absent(s, &remote).await?;
            s.rename(&tmp, &remote).await.map_err(|_| FAILED)?;
        } else {
            if fs::try_exists(&local).await.map_err(|_| LOCAL)? {
                return Err(EXISTS.into());
            }
            let mut input = s.open(&remote).await.map_err(|_| FAILED)?;
            let tmp = self.local.join(&temp);
            let (mut output, offset) = if self.partial.is_some() {
                let meta = fs::symlink_metadata(&tmp).await.map_err(|_| CHANGED)?;
                if !meta.is_file() {
                    return Err(CHANGED.into());
                }
                let offset = meta.len();
                let prefix = fs::File::open(&tmp).await.map_err(|_| LOCAL)?;
                self.verify(&mut input, prefix, offset, item.size, p)
                    .await?;
                let out = fs::OpenOptions::new()
                    .append(true)
                    .open(&tmp)
                    .await
                    .map_err(|_| LOCAL)?;
                (out, offset)
            } else {
                let mut opts = fs::OpenOptions::new();
                opts.write(true).create_new(true);
                #[cfg(unix)]
                opts.mode(0o600);
                let out = opts.open(&tmp).await.map_err(|_| EXISTS)?;
                self.partial = Some(temp);
                (out, 0)
            };
            self.stream(&mut input, &mut output, offset, item.size, p)
                .await?;
            output.sync_all().await.map_err(|_| LOCAL)?;
            drop(output);
            p.check().await?;
            self.parents(s, &item.name).await?;
            let meta = fs::symlink_metadata(&tmp).await.map_err(|_| LOCAL)?;
            if !meta.is_file()
                || meta.len() != item.size
                || self.inspect(s, &item.name).await? != *item
            {
                return Err(CHANGED.into());
            }
            // 不用会覆盖已有目标的 rename，创建同目录硬链接后仅清理本任务的临时名字。
            fs::hard_link(&tmp, &local)
                .await
                .map_err(|_| "目标已存在或文件系统不支持硬链接，未覆盖")?;
            let _ = fs::remove_file(tmp).await;
        }
        Ok(())
    }

    // 断线后先逐块比对已有前缀，任何差异都不拼接到旧文件。
    async fn verify(
        &self,
        input: &mut (impl AsyncRead + Unpin),
        mut prefix: impl AsyncRead + Unpin,
        offset: u64,
        size: u64,
        p: &mut Progress<'_>,
    ) -> Result<()> {
        if offset > size {
            return Err(CHANGED.into());
        }
        p.send(self, "verifying", offset, true);
        let mut a = vec![0; 128 * 1024];
        let mut b = vec![0; a.len()];
        let mut remaining = offset;
        while remaining > 0 {
            p.check().await?;
            let n = remaining.min(a.len() as u64) as usize;
            input.read_exact(&mut a[..n]).await.map_err(|_| FAILED)?;
            prefix.read_exact(&mut b[..n]).await.map_err(|_| FAILED)?;
            if a[..n] != b[..n] {
                return Err(CHANGED.into());
            }
            remaining -= n as u64;
        }
        Ok(())
    }
    async fn stream(
        &self,
        input: &mut (impl AsyncRead + Unpin),
        output: &mut (impl AsyncWrite + Unpin),
        mut offset: u64,
        size: u64,
        p: &mut Progress<'_>,
    ) -> Result<()> {
        let mut buf = vec![0; 128 * 1024];
        p.send(self, "running", offset, offset > 0);
        loop {
            p.check().await?;
            let n = input.read(&mut buf).await.map_err(|_| "读取中断，请重试")?;
            if n == 0 {
                break;
            }
            offset += n as u64;
            if offset > size {
                return Err(CHANGED.into());
            }
            output
                .write_all(&buf[..n])
                .await
                .map_err(|_| "写入中断，请重试")?;
            p.send(self, "running", offset, offset > 0);
        }
        if offset != size {
            return Err(CHANGED.into());
        }
        output.flush().await.map_err(|_| FAILED.into())
    }
}

#[cfg(test)]
pub(super) async fn test_copy(s: &SftpSession, dir: &Path, name: &str, upload: bool) -> Result<()> {
    let mut plan = Plan::new(dir.canonicalize().unwrap(), "/".into(), name.into(), upload);
    let (_tx, signal) = watch::channel(Signal::Run);
    let mut p = Progress {
        signal,
        slots: &Semaphore::new(2),
        permit: None,
        session: None,
        output: &Channel::new(|_| Ok(())),
        last: Instant::now(),
    };
    plan.run(s, &mut p).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn paused_job_yields_slot_and_honours_cancel() {
        let (tx, signal) = watch::channel(Signal::Run);
        let slots = Semaphore::new(1);
        let mut p = Progress {
            signal,
            slots: &slots,
            permit: None,
            session: None,
            output: &Channel::new(|_| Ok(())),
            last: Instant::now(),
        };
        p.check().await.unwrap();
        assert_eq!(slots.available_permits(), 0);
        tx.send_replace(Signal::Pause);
        let (result, _) = tokio::join!(p.check(), async {
            let permit = timeout(Duration::from_secs(1), slots.acquire())
                .await
                .unwrap()
                .unwrap();
            tx.send_replace(Signal::Run);
            drop(permit);
        });
        result.unwrap();
        tx.send_replace(Signal::Pause);
        let (result, _) = tokio::join!(p.check(), async {
            tokio::task::yield_now().await;
            tx.send_replace(Signal::Cancel);
        });
        assert_eq!(result, Err(STOP.into()));
    }

    #[tokio::test]
    #[ignore]
    async fn ssh_fixture_transfer_tree_and_resume() {
        let (a, secret, dir) = managed::tests::fixture();
        let (client, _) = managed::connect(a, secret).await.unwrap();
        let s = open(&client).await.unwrap();
        let src = dir.join("upload");
        let dest = dir.join("download");
        let remote = dir.join("remote");
        let bytes = (0..2_000_001).map(|n| (n % 251) as u8).collect::<Vec<_>>();
        fs::create_dir_all(src.join("tree/中文/empty"))
            .await
            .unwrap();
        fs::create_dir_all(&dest).await.unwrap();
        fs::write(src.join("tree/中文/.hidden"), &bytes)
            .await
            .unwrap();
        fs::write(src.join("tree/zero"), []).await.unwrap();
        test_copy(&s, &src, "tree", true).await.unwrap();
        assert!(test_copy(&s, &src, "tree", true).await.is_err());
        test_copy(&s, &dest, "tree", false).await.unwrap();
        assert!(dest.join("tree/中文/empty").is_dir());
        assert_eq!(fs::read(dest.join("tree/zero")).await.unwrap().len(), 0);
        assert!(fs::read(dest.join("tree/中文/.hidden")).await.unwrap() == bytes);

        let (_tx, signal) = watch::channel(Signal::Run);
        let mut p = Progress {
            signal,
            slots: &Semaphore::new(2),
            permit: None,
            session: None,
            output: &Channel::new(|_| Ok(())),
            last: Instant::now(),
        };
        for upload in [true, false] {
            let (from, to, name) = if upload {
                (&src, &remote, "resume-up")
            } else {
                (&remote, &dest, "resume-down")
            };
            fs::write(from.join(name), &bytes).await.unwrap();
            let mut plan = Plan::new(
                if upload { src.clone() } else { dest.clone() },
                "/".into(),
                name.into(),
                upload,
            );
            let temp = ".opshub-test.part";
            plan.partial = Some(temp.into());
            fs::write(to.join(temp), b"mismatch").await.unwrap();
            assert_eq!(plan.run(&s, &mut p).await, Err(CHANGED.into()));
            assert!(!to.join(name).exists());
            fs::write(to.join(temp), &bytes[..143001]).await.unwrap();
            plan.run(&s, &mut p).await.unwrap();
            assert!(fs::read(to.join(name)).await.unwrap() == bytes);
            assert!(!to.join(temp).exists());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(src.join("tree"), src.join("link")).unwrap();
            assert!(test_copy(&s, &src, "link", true).await.is_err());
        }
    }
}
