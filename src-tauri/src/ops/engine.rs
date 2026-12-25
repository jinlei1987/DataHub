//! Docker 命令只由 Rust 适配器构造。终端、文件和普通请求共享认证，不共享输入输出。
use super::{
    managed::{self, Links, Transport},
    ssh, Asset, Result,
};
use russh::ChannelMsg;
use std::{collections::HashMap, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    process::Command,
    sync::Mutex,
    time::{timeout, Instant},
};
const CLOSED: &str = "SSH 连接中断，请重新连接并核实状态";
const FAILED: &str = "Docker 数据传输中断，请核对操作结果";
const IDLE: Duration = Duration::from_secs(300);
pub(super) const SOCKET: &str = "--host=unix:///var/run/docker.sock";
pub(super) const LOCAL: &str = if cfg!(windows) {
    "--host=npipe:////./pipe/docker_engine"
} else {
    SOCKET
};
pub(super) fn program() -> &'static str {
    if cfg!(windows) {
        return "docker.exe";
    }
    [
        "/usr/local/bin/docker",
        "/opt/homebrew/bin/docker",
        "/Applications/Docker.app/Contents/Resources/bin/docker",
    ]
    .into_iter()
    .find(|s| std::path::Path::new(s).is_file())
    .unwrap_or("docker")
}
struct Cached {
    asset: Asset,
    client: Arc<Transport>,
    last: Instant,
}
type Slot = Arc<Mutex<Option<Cached>>>;
#[derive(Default, Clone)]
pub struct Pool(Arc<Mutex<HashMap<String, Slot>>>);
pub(super) enum Engine {
    Local,
    Legacy(Box<Asset>),
    Managed(Arc<Transport>),
}
impl Pool {
    pub(super) async fn open(
        &self,
        via: Option<&Asset>,
        links: &Links,
        password: String,
    ) -> Result<Engine> {
        let Some(a) = via else {
            return Ok(Engine::Local);
        };
        let Some(cfg) = &a.ssh else {
            let mut host = a.clone();
            ssh::resolve(&mut host).await?;
            return Ok(Engine::Legacy(Box::new(host)));
        };
        if cfg.fingerprint.is_empty() {
            return Err("请编辑 SSH 主机并核验指纹".into());
        }
        let slot = {
            let mut pool = self.0.lock().await;
            pool.retain(|_, v| {
                Arc::strong_count(v) > 1 || v.try_lock().map_or(true, |s| s.is_some())
            });
            pool.entry(a.id.clone()).or_default().clone()
        };
        let mut entry = slot.lock().await;
        if password.is_empty() {
            if let Some(client) = links.matching(a)? {
                return Ok(Engine::Managed(client));
            }
            if let Some(c) = entry.as_mut() {
                if c.last.elapsed() < IDLE
                    && managed::reusable(&c.asset, a)
                    && !c.client.is_closed()
                {
                    c.last = Instant::now();
                    return Ok(Engine::Managed(c.client.clone()));
                }
            }
        }
        *entry = None;
        let (transport, _) = links.login(a, password).await?;
        let client = Arc::new(transport);
        *entry = Some(Cached {
            asset: a.clone(),
            client: client.clone(),
            last: Instant::now(),
        });
        let weak = Arc::downgrade(&slot);
        let owner = Arc::downgrade(&client);
        tokio::spawn(async move {
            let mut delay = IDLE;
            loop {
                tokio::time::sleep(delay).await;
                let Some(slot) = weak.upgrade() else { break };
                let mut entry = slot.lock().await;
                let Some(c) = entry.as_ref() else { break };
                if !owner.ptr_eq(&Arc::downgrade(&c.client)) {
                    break;
                }
                delay = IDLE.saturating_sub(c.last.elapsed());
                if delay.is_zero() {
                    *entry = None;
                    break;
                }
            }
        });
        Ok(Engine::Managed(client))
    }
}
// OpenSSH 和 russh 的 exec 都经过远端登录 shell，逐参数引用，用户数据优先走 stdin。
pub(crate) fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}
pub(super) fn remote(args: &[&str]) -> String {
    format!(
        "docker {SOCKET} {}",
        args.iter().map(|v| quote(v)).collect::<Vec<_>>().join(" ")
    )
}
fn failure(code: u32, err: &[u8]) -> String {
    let err = String::from_utf8_lossy(err).to_ascii_lowercase();
    if err.contains("docker: not found") || err.contains("docker: command not found") {
        "未找到 Docker CLI，请在目标主机安装并检查 PATH"
    } else if err.contains("permission denied") {
        "访问被拒绝，请检查 SSH 认证或 Docker 权限"
    } else if err.contains("cannot connect") || err.contains("failed to connect") {
        "无法连接 Docker，请检查引擎和套接字"
    } else if err.contains("host key verification") {
        "系统 SSH 主机指纹核对失败"
    } else if err.contains("no such container") {
        "容器已不存在，请刷新列表"
    } else if err.contains("conflict") {
        "资源冲突或仍在使用，未强制覆盖或删除"
    } else if code == 73 {
        "文件已变化、已存在或是符号链接，请刷新后重试"
    } else if code == 74 {
        "无法保存或备份文件，请检查权限和空间"
    } else if code == 127 {
        "容器缺少所需的 shell 或命令"
    } else {
        "Docker 操作失败，请检查目标、参数、CLI 版本与权限"
    }
    .into()
}
const LIMIT: usize = 2 * 1024 * 1024;
pub(super) struct Output {
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}
async fn collect(
    mut reader: impl AsyncRead + Unpin,
    mut dst: impl AsyncWrite + Unpin,
    limit: u64,
) -> Result<()> {
    let n = tokio::io::copy(&mut (&mut reader).take(limit + 1), &mut dst)
        .await
        .map_err(|_| FAILED)?;
    if n > limit {
        return Err("Docker 返回内容过大，请缩小范围".into());
    }
    Ok(())
}
impl Engine {
    pub(super) fn closed(&self) -> bool {
        matches!(self,Self::Managed(c) if c.is_closed())
    }
    pub(super) async fn run(&self, args: &[&str], data: &[u8]) -> Result<Output> {
        let mut out = Vec::new();
        let err = self
            .pipe(
                args,
                data,
                &mut out,
                LIMIT as u64,
                if matches!(args.first(), Some(&"pull" | &"compose" | &"create")) {
                    600
                } else {
                    40
                },
            )
            .await?;
        Ok(Output { out, err })
    }
    pub(super) async fn pipe(
        &self,
        args: &[&str],
        mut src: impl AsyncRead + Unpin,
        mut dst: impl AsyncWrite + Unpin,
        limit: u64,
        seconds: u64,
    ) -> Result<Vec<u8>> {
        let mut err = Vec::new();
        let result = timeout(Duration::from_secs(seconds), async {
            if let Self::Managed(c) = self {
                let channel = c.channel_open_session().await.map_err(|_| CLOSED)?;
                channel.exec(true, remote(args)).await.map_err(|_| CLOSED)?;
                let (mut reader, writer) = channel.split();
                let send = async {
                    tokio::io::copy(&mut src, &mut writer.make_writer())
                        .await
                        .map_err(|_| FAILED)?;
                    writer.eof().await.map_err(|_| String::from(CLOSED))
                };
                let receive = async {
                    let mut total = 0;
                    let mut code = None;
                    while let Some(msg) = reader.wait().await {
                        match msg {
                            ChannelMsg::Data { data } => {
                                total += data.len() as u64;
                                if total > limit {
                                    return Err("Docker 返回内容过大".to_string());
                                }
                                dst.write_all(&data).await.map_err(|_| FAILED)?;
                            }
                            ChannelMsg::ExtendedData { data, .. } => {
                                if err.len() + data.len() > LIMIT {
                                    return Err("Docker 错误输出过大".into());
                                }
                                err.extend_from_slice(&data);
                            }
                            ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
                            ChannelMsg::Close => break,
                            ChannelMsg::Failure => return Err("SSH 主机拒绝执行命令".into()),
                            _ => {}
                        }
                    }
                    code.ok_or_else(|| CLOSED.to_string())
                };
                return tokio::try_join!(send, receive).map(|(_, code)| code);
            }
            let mut cmd = if let Self::Legacy(host) = self {
                let mut c = Command::new(ssh::program());
                c.args(ssh::args(host, true)).arg(remote(args));
                c
            } else {
                let mut c = Command::new(program());
                for key in [
                    "DOCKER_CONTEXT",
                    "DOCKER_HOST",
                    "DOCKER_TLS_VERIFY",
                    "DOCKER_CERT_PATH",
                ] {
                    c.env_remove(key);
                }
                c.arg(LOCAL).args(args);
                c
            };
            #[cfg(windows)]
            cmd.creation_flags(0x08000000);
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|_| "无法启动 Docker CLI 或系统 OpenSSH")?;
            let mut stdin = child.stdin.take().ok_or(FAILED)?;
            let stdout = child.stdout.take().ok_or(FAILED)?;
            let stderr = child.stderr.take().ok_or(FAILED)?;
            let send = async move {
                let result = tokio::io::copy(&mut src, &mut stdin).await;
                drop(stdin);
                result.map_err(|_| String::from(FAILED))
            };
            let (_, _, _, status) = tokio::try_join!(
                send,
                collect(stdout, &mut dst, limit),
                collect(stderr, &mut err, LIMIT as u64),
                async { child.wait().await.map_err(|_| String::from(FAILED)) }
            )?;
            Ok(status.code().unwrap_or(-1) as u32)
        })
        .await
        .map_err(|_| "请求超时，操作可能仍在执行，请先刷新核对")??;
        if result != 0 {
            return Err(failure(result, &err));
        }
        dst.flush().await.map_err(|_| FAILED)?;
        Ok(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore]
    async fn ssh_fixture_docker_pool() {
        let (a, secret, _) = managed::tests::fixture();
        let pool = Pool::default();
        let links = Links::default();
        let first = pool.open(Some(&a), &links, secret).await.unwrap();
        let next = pool.open(Some(&a), &links, String::new()).await.unwrap();
        assert!(
            matches!((&first,&next),(Engine::Managed(x),Engine::Managed(y)) if Arc::ptr_eq(x,y))
        );
        let (x, y) = tokio::join!(first.run(&["version"], &[]), next.run(&["ps"], &[]));
        assert_eq!(x.unwrap().out, b"fixture-ok\n");
        assert_eq!(y.unwrap().out, b"fixture-ok\n");
        let mut changed = a.clone();
        changed.project = "another".into();
        assert!(!managed::reusable(&a, &changed));
        changed = a.clone();
        changed.ssh.as_mut().unwrap().fingerprint.push('x');
        assert!(!managed::reusable(&a, &changed));
        assert!(pool
            .open(Some(&changed), &links, String::new())
            .await
            .is_err());
    }
}
