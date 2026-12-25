use super::{
    managed::{Links, Transport},
    uuid, Result,
};
use crate::{audit, service::Service, vault::Snapshot};
use russh::ChannelMsg;
use serde_json::{json, Value};
use std::{collections::HashSet, time::Duration};
use tauri::State;
use tokio::time::timeout;

// 固定采样脚本只取进程名，不采集可能包含口令的进程参数或环境变量。
const SAMPLE: &str = r#"export LC_ALL=C
test -r /proc/stat && test -r /proc/net/dev || exit 1
awk '/^cpu / {printf "cpu %.0f %.0f\n",$2+$3+$4+$5+$6+$7+$8+$9,$5+$6;exit}' /proc/stat
awk '/MemTotal:/{t=$2} /MemAvailable:/{a=$2} END{print "mem",t,a}' /proc/meminfo
df -Pk / | awk 'NR==2{print "disk",$2,$3}'
awk 'NR>2 && $1!="lo:"{r+=$2;t+=$10} END{printf "net %.0f %.0f\n",r,t}' /proc/net/dev
awk '{print "load",$1,$2,$3}' /proc/loadavg
df -Pk | awk 'NR>1 && $1 ~ /^\/dev\// {print "mount",$2,$3,$6}' | head -n 64
awk '$3 ~ /^(sd[a-z]+|vd[a-z]+|xvd[a-z]+|nvme[0-9]+n[0-9]+|mmcblk[0-9]+)$/ {print "io",$3,$6,$10}' /proc/diskstats | head -n 64
(ps -eo pid=,pcpu=,pmem=,stat=,rss=,etime=,comm= --sort=-pcpu 2>/dev/null || ps -o pid,comm | awk 'NR>1{print $1,"-","-",$2}') | head -n 30"#;
const NO_OUTPUT: &str = "无法打开执行通道，请确认主机支持独立命令会话";
const COMMAND_TIMEOUT: &str = "等待结果超时，远端命令可能仍在执行，请核对后再试";
pub(super) async fn execute(client: &Transport, cmd: &str, seconds: u64) -> Result<Value> {
    timeout(Duration::from_secs(seconds), collect(client, cmd))
        .await
        .map_err(|_| COMMAND_TIMEOUT)?
}
async fn collect(client: &Transport, cmd: &str) -> Result<Value> {
    let mut channel = client.channel_open_session().await.map_err(|_| NO_OUTPUT)?;
    channel.exec(true, cmd).await.map_err(|_| NO_OUTPUT)?;
    channel.eof().await.map_err(|_| NO_OUTPUT)?;
    let mut data = Vec::new();
    let mut code = None;
    let mut truncated = false;
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data: b } | ChannelMsg::ExtendedData { data: b, .. } => {
                let n = b.len().min(65536 - data.len());
                truncated |= n != b.len();
                data.extend_from_slice(&b[..n]);
            }
            ChannelMsg::ExitStatus { exit_status } => code = Some(exit_status),
            ChannelMsg::Failure => return Err(NO_OUTPUT.into()),
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok(
        json!({"output":String::from_utf8_lossy(&data),"code":code.ok_or("未收到退出码，执行结果未知")?,"truncated":truncated}),
    )
}
#[tauri::command]
pub async fn ssh_monitor(links: State<'_, Links>, session: String) -> Result<String> {
    let live = links.get(&session)?;
    let r = execute(&live.client, SAMPLE, 8).await?;
    let text = r["output"].as_str().unwrap_or_default();
    if r["code"] != 0 || !text.starts_with("cpu ") {
        return Err("监控需要 Linux /proc、awk、df 和 ps".into());
    }
    Ok(text.into())
}
#[tauri::command]
pub async fn ssh_batch(
    links: State<'_, Links>,
    session: String,
    targets: Vec<String>,
    command: String,
) -> Result<Vec<Value>> {
    if targets.is_empty()
        || targets.len() > 16
        || command.trim().is_empty()
        || command.len() > 8192
        || command
            .chars()
            .any(|v| v.is_control() && !matches!(v, '\n' | '\t'))
    {
        return Err("请检查目标主机和命令内容".into());
    }
    let base = links.get(&session)?;
    let mut seen = HashSet::new();
    let mut hosts = vec![];
    for id in &targets {
        let h = links.get(id)?;
        if h.asset.project != base.asset.project
            || h.asset.env != base.asset.env
            || !seen.insert(h.asset.id.clone())
        {
            return Err("只允许同项目、同环境的已连接主机，每台仅执行一次".into());
        }
        uuid(&h.asset.id)?;
        hosts.push(h);
    }
    let tasks = hosts.into_iter().map(|h| {
        let command = &command;
        async move {
            let result = execute(&h.client, command, 30).await;
            if let Ok(id) = uuid(&h.asset.id) {
                audit(
                    "ssh_command",
                    id,
                    result.as_ref().is_ok_and(|r| r["code"] == 0),
                )
            }
            json!({"id":h.asset.id,"result":result.unwrap_or_else(|error|json!({"error":error}))})
        }
    });
    Ok(futures_util::future::join_all(tasks).await)
}
// 收藏按项目隔离，WebView 的持久存储只获得密文。实际替换后的参数和输出不写入。
#[tauri::command]
pub fn ssh_book(
    service: State<Service>,
    links: State<Links>,
    session: String,
    seal: bool,
    data: Vec<u8>,
) -> Result<Vec<u8>> {
    let host = links.get(&session)?;
    let scope = format!("ssh-book-v1/{}", host.asset.project);
    if data.len() > 2_000_000 || (seal && data.len() > 400_000) {
        return Err("收藏内容过大".into());
    }
    if seal {
        let result = service.bin.vault.seal(
            &scope,
            &Snapshot {
                edit: None,
                name: "ssh".into(),
                value: data,
                ttl: 0,
            },
        );
        audit("ssh_book", uuid(&host.asset.id)?, result.is_ok());
        result
    } else {
        Ok(service.bin.vault.open(&scope, data)?.value)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore]
    async fn ssh_fixture_exec() {
        let (a, secret, _) = super::super::managed::tests::fixture();
        let (client, _) = super::super::managed::connect(a, secret).await.unwrap();
        let result = execute(&client, "printf fixture-ok", 8).await.unwrap();
        assert_eq!(result["code"], 0);
        assert_eq!(result["output"], "fixture-ok\n");
    }
}
