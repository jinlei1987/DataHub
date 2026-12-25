use super::{uuid, Asset, Result};
use crate::{audit, service::Service};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::{Arc, Mutex},
};
use tauri::{ipc::Channel, State};

struct Terminal {
    master: Box<dyn MasterPty + Send>,
    input: std::sync::mpsc::SyncSender<String>,
    kill: Box<dyn ChildKiller + Send + Sync>,
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.kill.kill();
    }
}
#[derive(Default, Clone)]
pub struct Sessions(Arc<Mutex<HashMap<String, Terminal>>>);
pub fn program() -> String {
    #[cfg(windows)]
    {
        format!(
            r"{}\System32\OpenSSH\ssh.exe",
            std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
        )
    }
    #[cfg(not(windows))]
    {
        "/usr/bin/ssh".into()
    }
}
pub(super) async fn resolve(a: &mut Asset) -> Result<()> {
    if let Some(b) = &a.bastion {
        a.port = b.resolve("ssh").await?;
    }
    Ok(())
}
pub fn args(a: &Asset, batch: bool) -> Vec<String> {
    // 跳过外部配置的代理命令和端口转发，交互会话由用户核对首次指纹。
    let mut opts = vec![
        "-F",
        "none",
        "-o",
        "ConnectTimeout=12",
        "-o",
        "ServerAliveInterval=20",
        "-o",
        "ForwardAgent=no",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "UpdateHostKeys=no",
        "-o",
        "PermitLocalCommand=no",
        "-e",
        "none",
    ];
    if batch {
        opts.extend([
            "-T",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "BatchMode=yes",
        ])
    } else {
        opts.extend(["-tt", "-o", "StrictHostKeyChecking=ask"])
    }
    let mut args: Vec<String> = opts.into_iter().map(str::to_owned).collect();
    if let Some(b) = &a.bastion {
        // 不把不同设备的指纹混存在临时回环端口下。
        args.extend(["-o".into(), b.ssh_alias()]);
    }
    args.extend([
        "-p".into(),
        a.port.to_string(),
        "-l".into(),
        a.user.clone(),
        a.host.clone(),
    ]);
    args
}
fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.clamp(2, 600),
        rows: rows.clamp(2, 250),
        pixel_width: 0,
        pixel_height: 0,
    }
}
const OFFLINE: &str = "终端已断开";
#[tauri::command]
pub async fn ssh_open(
    service: State<'_, Service>,
    sessions: State<'_, Sessions>,
    id: String,
    session: String,
    cols: u16,
    rows: u16,
    output: Channel<Vec<u8>>,
) -> Result<()> {
    let mut a = service.db.asset(&id, "ssh")?;
    resolve(&mut a).await?;
    let target = uuid(&id)?;
    uuid(&session)?;
    let mut cmd = CommandBuilder::new(program());
    cmd.args(args(&a, false));
    terminal(
        sessions.inner().clone(),
        target,
        session,
        cols,
        rows,
        output,
        cmd,
    )
}
pub(super) fn terminal(
    state: Sessions,
    target: uuid::Uuid,
    session: String,
    cols: u16,
    rows: u16,
    output: Channel<Vec<u8>>,
    mut cmd: CommandBuilder,
) -> Result<()> {
    let mut terminals = state.0.lock().map_err(|_| OFFLINE)?;
    if terminals.contains_key(&session) || terminals.len() >= 16 {
        return Err("终端重复或已达到 16 个会话上限".into());
    }
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(|_| "无法创建终端")?;
    let mut reader = pair.master.try_clone_reader().map_err(|_| OFFLINE)?;
    let mut writer = pair.master.take_writer().map_err(|_| OFFLINE)?;

    cmd.env("TERM", "xterm-256color");
    cmd.env("SSH_ASKPASS_REQUIRE", "never");
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|_| "无法启动终端，请检查本机命令行工具")?;
    drop(pair.slave);
    // 远端没有读入时不能阻塞 WebView 线程，也不能持有所有会话共用的锁。
    let (input, rx) = std::sync::mpsc::sync_channel::<String>(128);
    std::thread::spawn(move || {
        for text in rx {
            if writer.write_all(text.as_bytes()).is_err() {
                break;
            }
        }
    });
    terminals.insert(
        session.clone(),
        Terminal {
            master: pair.master,
            input,
            kill: child.clone_killer(),
        },
    );
    drop(terminals);
    audit("ssh_open", target, true);
    std::thread::spawn(move || {
        let mut buf = [0; 8192];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || output.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
        if let Ok(mut map) = state.0.lock() {
            map.remove(&session);
        }
        let _ = child.wait();
        let _ = output.send(Vec::new());
        audit("ssh_end", target, true);
    });
    Ok(())
}
#[tauri::command]
pub fn ssh_input(sessions: State<Sessions>, session: String, text: String) -> Result<()> {
    if text.len() > 65536 {
        return Err("单次输入不能超过 64 KiB".into());
    }
    sessions
        .0
        .lock()
        .map_err(|_| OFFLINE)?
        .get_mut(&session)
        .ok_or(OFFLINE)?
        .input
        .try_send(text)
        .map_err(|_| "终端输入繁忙或已断开".into())
}
#[tauri::command]
pub fn ssh_resize(sessions: State<Sessions>, session: String, cols: u16, rows: u16) -> Result<()> {
    sessions
        .0
        .lock()
        .map_err(|_| OFFLINE)?
        .get(&session)
        .ok_or(OFFLINE)?
        .master
        .resize(size(cols, rows))
        .map_err(|_| OFFLINE.into())
}
#[tauri::command]
pub fn ssh_close(sessions: State<Sessions>, session: String) -> Result<()> {
    sessions.0.lock().map_err(|_| OFFLINE)?.remove(&session);
    Ok(())
}
