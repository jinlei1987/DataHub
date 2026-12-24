use super::{ssh, Asset, Result};
use serde_json::{json, Value};
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

// 只请求展示所需的字段，环境变量、标签、启动参数和网络驱动选项均不离开 Docker CLI。
const DETAILS: &str = concat!(
    r#"{"ports":{{json .NetworkSettings.Ports}},"bindings":{{json .HostConfig.PortBindings}},"#,
    r#""mounts":[{{range $i,$m := .Mounts}}{{if $i}},{{end}}"#,
    r#"{"kind":{{json $m.Type}},"source":{{json $m.Source}},"target":{{json $m.Destination}},"writable":{{json $m.RW}}}{{end}}],"#,
    r#""networks":[{{$sep := ""}}{{range $name,$n := .NetworkSettings.Networks}}{{if $n}}{{$sep}}{{$sep = ","}}"#,
    r#"{"name":{{json $name}},"ipv4":{{json $n.IPAddress}},"ipv6":{{json $n.GlobalIPv6Address}},"gateway":{{json $n.Gateway}}}{{end}}{{end}}]}"#
);

#[derive(serde::Deserialize)]
struct Binding {
    #[serde(rename = "HostIp")]
    host: String,
    #[serde(rename = "HostPort")]
    port: String,
}
type Ports = std::collections::BTreeMap<String, Option<Vec<Binding>>>;

#[derive(serde::Deserialize, serde::Serialize)]
struct Mount {
    kind: String,
    source: String,
    target: String,
    writable: bool,
}
#[derive(serde::Deserialize, serde::Serialize)]
struct Network {
    name: String,
    ipv4: String,
    ipv6: String,
    gateway: String,
}
#[derive(serde::Deserialize)]
struct Details {
    ports: Option<Ports>,
    bindings: Option<Ports>,
    mounts: Vec<Mount>,
    networks: Vec<Network>,
}

fn details(text: &str) -> Result<Value> {
    let data: Details =
        serde_json::from_str(text).map_err(|_| "容器详情格式无效，请检查 Docker 版本")?;
    let mut ports = Vec::new();
    let mut active = data.ports.unwrap_or_default();
    // 停止的容器可能只有配置，不能将配置端口当作正在监听的端口。
    for (key, bindings) in data.bindings.unwrap_or_default() {
        if active
            .get(&key)
            .and_then(Option::as_ref)
            .is_some_and(|list| !list.is_empty())
        {
            continue;
        }
        let bindings = bindings.unwrap_or_default();
        if !bindings.is_empty() {
            active.remove(&key);
            for b in bindings {
                ports.push(json!({"target":key,"host":b.host,"port":b.port,"mode":"configured"}));
            }
        }
    }
    for (key, bindings) in active {
        let bindings = bindings.unwrap_or_default();
        if bindings.is_empty() {
            ports.push(json!({"target":key,"mode":"exposed"}));
        }
        for b in bindings {
            ports.push(json!({"target":key,"host":b.host,"port":b.port,"mode":"published"}));
        }
    }
    Ok(json!({"ports":ports,"mounts":data.mounts,"networks":data.networks}))
}

pub struct Operation<'a> {
    args: Vec<&'a str>,
    pub change: Option<&'static str>,
    action: &'a str,
}
pub fn operation<'a>(action: &'a str, id: &'a str) -> Result<Operation<'a>> {
    if action != "list" && (id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err("需要完整容器 ID".into());
    }
    // 参数列表仅含常量和校验过的容器 ID，禁止透传任意 Docker 或远程 shell 命令。
    let (args, change) = match action {
        "list" => (
            vec![
                "ps",
                "-a",
                "--no-trunc",
                "--format",
                r#"{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.State}}\t{{.Status}}\t{{.Label "com.docker.compose.project"}}"#,
            ],
            None,
        ),
        "details" => (vec!["container", "inspect", "--format", DETAILS, id], None),
        "stats" => (
            vec!["stats", "--no-stream", "--format", "{{json .}}", id],
            None,
        ),
        "logs" => (vec!["logs", "--timestamps", "--tail", "200", id], None),
        "start" => (vec!["start", id], Some("启动")),
        "stop" => (vec!["stop", id], Some("停止")),
        "restart" => (vec!["restart", id], Some("重启")),
        _ => return Err("不支持此容器操作".into()),
    };
    Ok(Operation {
        args,
        change,
        action,
    })
}
fn command(via: Option<&Asset>, op: &Operation) -> Command {
    if let Some(a) = via {
        let mut c = Command::new(ssh::program());
        c.args(ssh::args(a, true))
            .arg("docker")
            .arg("--host=unix:///var/run/docker.sock");
        for s in &op.args {
            c.arg(format!("'{s}'"));
        }
        return c;
    }
    #[cfg(windows)]
    let mut c = Command::new("docker.exe");
    #[cfg(not(windows))]
    let mut c = Command::new(
        [
            "/usr/local/bin/docker",
            "/opt/homebrew/bin/docker",
            "/Applications/Docker.app/Contents/Resources/bin/docker",
        ]
        .into_iter()
        .find(|s| std::path::Path::new(s).is_file())
        .unwrap_or("docker"),
    );
    // 不继承用户当前选择的远程 Docker context。
    c.env_remove("DOCKER_CONTEXT")
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_TLS_VERIFY")
        .env_remove("DOCKER_CERT_PATH")
        .arg(if cfg!(windows) {
            "--host=npipe:////./pipe/docker_engine"
        } else {
            "--host=unix:///var/run/docker.sock"
        })
        .args(&op.args);
    c
}
async fn read(pipe: impl tokio::io::AsyncRead + Unpin) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.take(2_097_153)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| "容器输出读取失败")?;
    if bytes.len() > 2_097_152 {
        return Err("容器返回超过 2 MiB，请缩小日志量".into());
    }
    Ok(bytes)
}
fn listing(text: &str) -> Result<Value> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let cols: Vec<_> = line.split('\t').collect();
        if cols.len() < 5 || cols[0].len() != 64 || !cols[0].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Docker 容器列表格式无效".into());
        }
        rows.push(json!({"id":cols[0],"name":cols[1],"image":cols[2],"state":cols[3],"status":cols[4],"compose":cols.get(5).unwrap_or(&"")}));
    }
    Ok(json!({"containers":rows}))
}
pub async fn execute(via: Option<&Asset>, op: &Operation<'_>) -> Result<Value> {
    let mut cmd = command(via, op);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "无法启动系统 Docker CLI 或 OpenSSH")?;
    let out = child.stdout.take().ok_or("无法读取容器输出")?;
    let err = child.stderr.take().ok_or("无法读取容器输出")?;
    let (stdout, stderr, status) = tokio::time::timeout(Duration::from_secs(40), async {
        tokio::try_join!(read(out), read(err), async {
            child
                .wait()
                .await
                .map_err(|_| String::from("Docker 命令中断"))
        })
    })
    .await
    .map_err(|_| "Docker 请求超时，请刷新核实状态")??;
    if !status.success() {
        return Err(if via.is_some() {
            "远程 Docker 操作失败，请核对主机指纹、SSH 密钥和远程 Docker 权限"
        } else {
            "本机 Docker 操作失败，请检查引擎和容器状态"
        }
        .into());
    }
    let text = String::from_utf8_lossy(&stdout);
    match op.action {
        "list" => listing(&text),
        "details" => details(&text),
        "logs" => {
            let err = String::from_utf8_lossy(&stderr);
            let mut lines: Vec<_> = text.lines().chain(err.lines()).collect();
            lines.sort_by_key(|line| line.split_whitespace().next().unwrap_or(""));
            Ok(json!({"logs":lines.join("\n")}))
        }
        "stats" => serde_json::from_str(&text).map_err(|_| "无法读取资源用量".into()),
        _ => Ok(json!({"ok":true})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compose_rows() {
        let id = "c".repeat(64);
        let data = listing(&format!(
            "{id}\tweb\tapp:v1\trunning\tUp\tshop\n{id}\tcache\tredis\texited\tExit\t"
        ))
        .unwrap();
        assert_eq!(data["containers"][0]["compose"], "shop");
        assert_eq!(data["containers"][1]["compose"], "");
        assert!(listing("broken").is_err());
    }

    #[test]
    fn details_require_full_id_and_only_read_selected_fields() {
        assert!(operation("details", "abc").is_err());
        assert!(operation("details", &"z".repeat(64)).is_err());
        let id = "a".repeat(64);
        let op = operation("details", &id).unwrap();
        assert!(op.change.is_none());
        assert_eq!(op.args, ["container", "inspect", "--format", DETAILS, &id]);
        assert!(!DETAILS.contains('\'') && !DETAILS.contains(".Env"));
        assert!(details("bad data").is_err());
        let empty = details(r#"{"ports":null,"bindings":null,"mounts":[],"networks":[]}"#).unwrap();
        assert_eq!(empty["ports"], json!([]));
    }

    #[test]
    fn separate_published_configured_and_unpublished_ports() {
        let info = details(r#"{
            "ports":{"80/tcp":[{"HostIp":"::","HostPort":"8080"},{"HostIp":"0.0.0.0","HostPort":"8080"}],"53/udp":null},
            "bindings":{"80/tcp":[{"HostIp":"","HostPort":"8080"}],"81/tcp":[{"HostIp":"","HostPort":""}]},
            "mounts":[{"kind":"bind","source":"/demo","target":"/app","writable":false}],
            "networks":[{"name":"demo","ipv4":"","ipv6":"::1","gateway":"","driver":"private-option"}]
        }"#).unwrap();
        assert_eq!(info["ports"].as_array().unwrap().len(), 4);
        assert_eq!(info["ports"][0]["mode"], "configured");
        assert_eq!(info["ports"][1]["mode"], "exposed");
        assert_eq!(info["ports"][2]["host"], "::");
        assert_eq!(info["mounts"][0]["writable"], false);
        assert!(!info.to_string().contains("private-option"));
    }
}
