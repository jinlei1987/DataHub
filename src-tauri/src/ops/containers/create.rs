use super::*;
use resources::{image, name};
fn args(o: &Options, n: &str) -> Result<Vec<String>> {
    name(&o.name)?;
    image(&o.image)?;
    if o.env.len() > 65536
        || o.mounts.len() + o.ports.len() > 4096
        || !matches!(
            o.restart.as_str(),
            "no" | "always" | "unless-stopped" | "on-failure"
        )
    {
        return Err("配置过长或重启策略无效".into());
    }
    let mut cmd = vec![
        "create".into(),
        "--pull=never".into(),
        "--name".into(),
        n.into(),
        "--restart".into(),
        o.restart.clone(),
    ];
    for line in o.ports.lines().filter(|s| !s.is_empty()) {
        let (a, b) = line
            .split_once(':')
            .ok_or("端口格式应为 主机端口:容器端口")?;
        if ![a, b].iter().all(|s| s.parse::<u16>().is_ok_and(|v| v > 0)) {
            return Err("端口超出范围".into());
        }
        cmd.extend(["--publish".into(), line.into()]);
    }
    for line in o.mounts.lines().filter(|s| !s.is_empty()) {
        let (pair, mode) = line
            .strip_suffix(":ro")
            .map_or((line, ""), |s| (s, ",readonly"));
        let (src, dst) = pair
            .split_once(':')
            .ok_or("挂载格式应为 卷名或主机路径:/容器路径[:ro]")?;
        if !dst.starts_with('/')
            || dst.contains(':')
            || line.contains([',', '"'])
            || line.chars().any(char::is_control)
            || pair.split('/').any(|s| s == "..")
        {
            return Err("挂载路径无效".into());
        }
        let kind = if src.starts_with('/') {
            "bind"
        } else {
            name(src)?;
            "volume"
        };
        cmd.extend([
            "--mount".into(),
            format!("type={kind},src={src},dst={dst}{mode}"),
        ]);
    }
    for line in o.env.lines() {
        let (key, _) = line.split_once('=').ok_or("每行环境变量必须包含等号")?;
        if key.is_empty()
            || key.as_bytes()[0].is_ascii_digit()
            || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || line.chars().any(char::is_control)
        {
            return Err("环境变量格式无效".into());
        }
    }
    if !o.env.is_empty() {
        cmd.extend(["--env-file".into(), "/dev/stdin".into()]);
    }
    cmd.push(o.image.clone());
    Ok(cmd)
}
pub(super) fn preview(o: &Options) -> Result<String> {
    args(o, &o.name)?;
    Ok(format!("\n重启策略 {} · 环境变量 {} 项\n端口（所有网卡）{}\n挂载（可访问主机数据）{}\n仅使用上述配置和镜像默认值，不继承旧参数。",o.restart,o.env.lines().count(),o.ports,o.mounts))
}
async fn candidate(e: &Engine, o: &Options, n: &str) -> Result<String> {
    let mut cmd = args(o, n)?;
    // Windows 上 Docker CLI 无 /dev/stdin，使用当前用户的随机临时文件，值不进入命令行。
    let mut temp = None;
    if cfg!(windows) && matches!(e, Engine::Local) && !o.env.is_empty() {
        use tokio::io::AsyncWriteExt;
        let p = std::env::temp_dir().join(format!("opshub-{}.env", uuid::Uuid::new_v4()));
        let mut f = tokio::fs::File::create_new(&p)
            .await
            .map_err(|_| "无法创建环境文件")?;
        if f.write_all(o.env.as_bytes()).await.is_err() || f.sync_all().await.is_err() {
            drop(f);
            let _ = tokio::fs::remove_file(&p).await;
            return Err("无法写入环境文件".into());
        }
        let i = cmd.len() - 2;
        cmd[i] = p.to_string_lossy().to_string();
        temp = Some(p);
    }
    let argv: Vec<_> = cmd.iter().map(String::as_str).collect();
    let output = e
        .run(
            &argv,
            if temp.is_some() {
                &[]
            } else {
                o.env.as_bytes()
            },
        )
        .await;
    if let Some(p) = temp {
        tokio::fs::remove_file(p)
            .await
            .map_err(|_| "未能清理临时环境文件，请检查临时目录和容器状态")?
    }
    let id = String::from_utf8(output?.out)
        .map_err(|_| "请刷新核实创建结果")?
        .trim()
        .to_owned();
    check_id(&id)?;
    Ok(id)
}
pub(super) async fn apply(e: &Engine, action: &str, id: &str, o: &Options) -> Result<Value> {
    if action == "create" {
        let created = candidate(e, o, &o.name).await?;
        e.run(&["start", &created], &[])
            .await
            .map_err(|_| "已创建，启动未确认，请刷新核实状态")?;
        return Ok(json!({"created":created}));
    }
    // 旧容器仍可启动，候选创建阶段不抢占原名。Compose 服务必须从项目配置部署。
    let info=e.run(&["container","inspect","--format",r#"{{.Name}} {{.State.Status}} {{if index .Config.Labels "com.docker.compose.project"}}compose{{else}}single{{end}}"#,id],&[]).await?;
    let text = String::from_utf8_lossy(&info.out);
    let v = text.split_whitespace().collect::<Vec<_>>();
    if v.len() != 3
        || v[0] != format!("/{}", o.name)
        || v[2] != "single"
        || !matches!(v[1], "running" | "exited" | "created")
    {
        return Err("只允许重建同名独立容器，Compose 服务请从配置部署".into());
    }
    let running = v[1] == "running";
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let temp = format!("opshub-new-{suffix}");
    let backup = format!("{}-old-{}", o.name, &suffix[..8]);
    let new = candidate(e, o, &temp).await?;
    if running {
        e.run(&["stop", id], &[])
            .await
            .map_err(|_| "停止结果不确定，未切换，请刷新核实新旧容器")?;
    }
    let mut renamed = false;
    let mut switched = false;
    let result = async {
        e.run(&["rename", id, &backup], &[]).await?;
        renamed = true;
        e.run(&["rename", &new, &o.name], &[]).await?;
        switched = true;
        e.run(&["start", &new], &[]).await
    }
    .await;
    if result.is_err() {
        // 仅当引擎明确证明候选未运行时回退，避免断线后双实例写同一卷。
        let state = e
            .run(
                &[
                    "container",
                    "inspect",
                    "--format",
                    "{{.State.Status}}",
                    &new,
                ],
                &[],
            )
            .await;
        let safe = state
            .is_ok_and(|r| matches!(String::from_utf8_lossy(&r.out).trim(), "created" | "exited"));
        if !safe
            || (switched && e.run(&["rename", &new, &temp], &[]).await.is_err())
            || (renamed && e.run(&["rename", id, &o.name], &[]).await.is_err())
            || (running && e.run(&["start", id], &[]).await.is_err())
        {
            return Err(format!(
                "切换未确认，请核实原容器 {} 和新容器 {}，不要重复提交",
                &id[..12],
                &new[..12]
            ));
        }
        return Err(format!("重建失败，已恢复旧容器，候选保留为 {temp}"));
    }
    Ok(json!({"created":new,"backup":backup}))
}
