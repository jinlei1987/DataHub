//! 可选原生导出。命令固定，密码不进入参数、SSH 命令或日志。
use super::*;
use russh::ChannelMsg;
use std::process::Stdio;
use tokio::{
    io::AsyncWriteExt,
    process::{ChildStdin, Command},
};

const FAILED: &str =
    "原生导出失败，请核对工具版本和权限。SSH 主机需预先配置数据库凭据，也可直接使用 JDBC";
fn args(p: &Profile, remote: bool) -> Result<Vec<String>> {
    if p.database.is_empty()
        || !p
            .database
            .chars()
            .all(|c| c.is_alphanumeric() || "_.$-".contains(c))
    {
        return Err("请使用标准数据库名".into());
    }
    let mut args = if p.kind == "mysql" {
        let mut args = vec![
            "--protocol=TCP",
            "--single-transaction",
            "--quick",
            "--skip-add-drop-table",
            "--no-tablespaces",
            "--set-gtid-purged=OFF",
        ];
        if !remote {
            args.insert(0, "--no-defaults");
        }
        if p.tls {
            args.push("--ssl-mode=VERIFY_IDENTITY");
        }
        args
    } else {
        vec!["--no-password", "--format=custom"]
    }
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>();
    args.extend([format!("--host={}", p.host), format!("--port={}", p.port)]);
    if p.kind == "mysql" {
        args.extend([
            format!("--user={}", p.username),
            "--".into(),
            p.database.clone(),
        ]);
    } else {
        args.extend([
            format!("--username={}", p.username),
            format!("--dbname={}", p.database),
        ]);
    }
    Ok(args)
}

pub(super) async fn dump(
    service: &Service,
    p: &Profile,
    secret: &str,
    remote: bool,
    to: &mut ChildStdin,
) -> Result<()> {
    let mysql = p.kind == "mysql";
    let name = if mysql { "mysqldump" } else { "pg_dump" };
    let args = args(p, remote)?;
    if remote {
        let client = service.tunnel_client(p).await?;
        let mut channel = client.channel_open_session().await.map_err(|_| FAILED)?;
        let quoted = args
            .iter()
            .map(|a| crate::ops::engine::quote(a))
            .collect::<Vec<_>>()
            .join(" ");
        let prefix = if !mysql && p.tls {
            "PGSSLMODE=verify-full "
        } else {
            ""
        };
        channel
            .exec(true, format!("{prefix}{name} {quoted}"))
            .await
            .map_err(|_| FAILED)?;
        channel.eof().await.map_err(|_| FAILED)?;
        let mut status = None;
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } => to.write_all(&data).await.map_err(|_| FAILED)?,
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                ChannelMsg::Close => break,
                ChannelMsg::Failure | ChannelMsg::ExitSignal { .. } => return Err(FAILED.into()),
                _ => {}
            }
        }
        if status != Some(0) {
            return Err(FAILED.into());
        }
    } else {
        let binary = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        };
        let mut dirs = vec![];
        #[cfg(not(windows))]
        dirs.extend(
            [
                "/opt/homebrew/bin",
                "/opt/homebrew/opt/libpq/bin",
                "/opt/homebrew/opt/mysql-client/bin",
                "/usr/local/mysql/bin",
                "/usr/local/bin",
                "/usr/bin",
            ]
            .map(PathBuf::from),
        );
        dirs.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        let executable = dirs
            .into_iter()
            .filter(|p| p.is_absolute())
            .map(|p| p.join(&binary))
            .find(|file| file.is_file())
            .ok_or("本机未找到官方工具，请切换到 JDBC，无需安装客户端")?;
        let mut cmd = Command::new(executable);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        cmd.env_clear();
        for key in ["SystemRoot", "WINDIR", "HOME", "USERPROFILE", "APPDATA"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        if mysql {
            cmd.env("MYSQL_PWD", secret);
        } else {
            cmd.env("PGPASSWORD", secret)
                .env("PGSSLMODE", if p.tls { "verify-full" } else { "prefer" });
        }
        let mut child = cmd
            .args(args)
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| FAILED)?;
        tokio::io::copy(&mut child.stdout.take().ok_or(FAILED)?, to)
            .await
            .map_err(|_| FAILED)?;
        if !child.wait().await.map_err(|_| FAILED)?.success() {
            return Err(FAILED.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_tools_cannot_override_the_selected_database() {
        let mut p = Profile {
            kind: "postgres".into(),
            database: "host=other".into(),
            ..Default::default()
        };
        assert!(args(&p, false).is_err());
        p.database = "test".into();
        assert!(args(&p, true).unwrap().contains(&"--no-password".into()));
        p.kind = "mysql".into();
        let local = args(&p, false).unwrap();
        assert_eq!(local[0], "--no-defaults");
        assert_eq!(&local[local.len() - 2..], ["--", "test"]);
    }
}
