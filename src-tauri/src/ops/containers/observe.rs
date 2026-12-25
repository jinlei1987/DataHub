// 只取 Compose 关系和状态字段。健康检查的输出、命令和环境变量不进入 IPC。
use super::*;
const FORMAT: &str = concat!(
    r#"{"id":{{json .Id}},"name":{{json .Name}},"image":{{json .Config.Image}},"#,
    r#""project":{{json (index .Config.Labels "com.docker.compose.project")}},"#,
    r#""service":{{json (index .Config.Labels "com.docker.compose.service")}},"#,
    r#""oneoff":{{json (index .Config.Labels "com.docker.compose.oneoff")}},"#,
    r#""depends":{{json (index .Config.Labels "com.docker.compose.depends_on")}},"#,
    r#""ports":{{json .NetworkSettings.Ports}},"bindings":{{json .HostConfig.PortBindings}},"mounts":[],"networks":[],"#,
    r#""state":{{json .State.Status}},"exit":{{.State.ExitCode}},"oom":{{.State.OOMKilled}},"#,
    r#""restarts":{{.RestartCount}},"policy":{{json .HostConfig.RestartPolicy.Name}},"#,
    r#""started":{{json .State.StartedAt}},"finished":{{json .State.FinishedAt}},"#,
    r#""engineError":{{if .State.Error}}true{{else}}false{{end}},"#,
    r#""health":{{if index .State "Health"}}{{json .State.Health.Status}},"streak":{{.State.Health.FailingStreak}}{{else}}null,"streak":0{{end}}}"#
);

fn parse(line: &str, id: &str, project: Option<&str>) -> Result<Value> {
    let mut v: Value = serde_json::from_str(line).map_err(|_| "无法解析 Docker 状态")?;
    if v["id"] != id || project.is_some_and(|p| v["project"] != p) {
        return Err("容器归属已变化，请刷新".into());
    }
    let name = v["name"]
        .as_str()
        .unwrap_or_default()
        .trim_start_matches('/');
    v["name"] = json!(name);
    let deps: Vec<_> = v["depends"]
        .as_str()
        .unwrap_or_default()
        .split(',')
        .filter_map(|part| {
            let mut fields = part.split(':');
            let name = resources::name(fields.next()?).ok()?;
            let condition = match fields.next() {
                Some("service_healthy") => "健康",
                Some("service_started") => "启动",
                Some("service_completed_successfully") => "正常完成",
                _ => "依赖",
            };
            Some(json!({"name":name,"condition":condition}))
        })
        .collect();
    v["depends"] = json!(deps);
    v["ports"] = docker::details(line)?["ports"].take();
    let obj = v.as_object_mut().ok_or("无法读取状态")?;
    for key in ["bindings", "mounts", "networks"] {
        obj.remove(key);
    }
    Ok(v)
}

async fn inspect(e: &Engine, ids: &[&str], project: Option<&str>) -> Result<Vec<Value>> {
    let mut result = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(32) {
        for id in chunk {
            check_id(id)?;
        }
        let mut args = vec!["container", "inspect", "--format", FORMAT];
        args.extend_from_slice(chunk);
        let out = e.run(&args, &[]).await?;
        let mut lines = std::str::from_utf8(&out.out)
            .map_err(|_| "状态编码异常")?
            .lines();
        for id in chunk {
            result.push(parse(
                lines.next().ok_or("容器已变化，请刷新")?,
                id,
                project,
            )?);
        }
    }
    Ok(result)
}
pub(super) async fn diagnose(e: &Engine, id: &str) -> Result<Value> {
    inspect(e, &[id], None)
        .await?
        .pop()
        .ok_or("未找到容器".into())
}
pub(super) async fn project(e: &Engine, project: &str) -> Result<Value> {
    resources::name(project)?;
    let filter = format!("label=com.docker.compose.project={project}");
    let out = e
        .run(&["ps", "-aq", "--no-trunc", "--filter", &filter], &[])
        .await?;
    let ids: Vec<_> = std::str::from_utf8(&out.out)
        .map_err(|_| "项目列表编码异常")?
        .lines()
        .collect();
    let mut rows = inspect(e, &ids, Some(project)).await?;
    rows.retain(|v| {
        !v["oneoff"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("true"))
    });
    Ok(json!({"rows":rows}))
}
