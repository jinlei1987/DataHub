//! Compose 单服务更新。只把已核对的配置快照通过 stdin 传递给 Compose。
//! 保留上个镜像的不可变 ID 和来源，不把 YAML 或环境变量放进容器标签。
use super::*;
mod comparison;
mod model;
#[cfg(test)]
mod tests;

const PROJECT: &str = "com.docker.compose.project";
const SERVICE: &str = "com.docker.compose.service";
const FILES: &str = "com.docker.compose.project.config_files";
const ENV_FILES: &str = "com.docker.compose.project.environment_file";
const ENV_SOURCE: &str = "io.opshub.compose.env-files";
const DIRECTORY: &str = "com.docker.compose.project.working_dir";
const HASH: &str = "com.docker.compose.config-hash";
const SOURCE: &str = "io.opshub.compose.source";
const PRIOR: &str = "io.opshub.compose.previous";
const PRIOR_TAG: &str = "io.opshub.compose.previous-tag";
const TAG: &str = "io.opshub.compose.tag";
const CHANGED: &str = "Compose 配置与现有服务不一致，请核对原 YAML、环境文件及工作目录";
const UNCERTAIN: &str = "无法确认 Compose 切换结果，请刷新并核对服务状态，勿重复提交";

fn valid_path(s: &str) -> bool {
    (s.starts_with('/') || std::path::Path::new(s).is_absolute())
        && s.len() <= 1024
        && !s.chars().any(char::is_control)
}
// Compose 按 -f 参数顺序记录路径。后面的配置会覆盖前面的字段，不能排序或去重。
// Docker 标签以逗号分隔，保留原串用于确认、切换和回滚时的身份核对。
pub(in crate::ops::containers) fn source_files(paths: &str) -> Result<Vec<&str>> {
    if paths == "-" {
        return Ok(vec!["-"]);
    }
    let files: Vec<_> = paths.split(',').collect();
    for (index, file) in files.iter().enumerate() {
        if !valid_path(file) || !(file.ends_with(".yml") || file.ends_with(".yaml")) {
            return Err(format!(
                "第 {} 个配置路径无法识别。请使用 YAML 绝对路径，文件名不能含逗号，也不能混用标准输入",
                index + 1
            ));
        }
    }
    Ok(files)
}

// --env-file 与服务定义里的 env_file 不同。未指定时保留 Compose 默认解析规则。
pub(in crate::ops::containers) fn environment_files(paths: &str) -> Result<Vec<&str>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    paths
        .split(',')
        .enumerate()
        .map(|(i, file)| {
            if !valid_path(file) {
                return Err(format!(
                    "第 {} 个环境文件路径无效，请核对原部署的绝对路径",
                    i + 1
                ));
            }
            Ok(file)
        })
        .collect()
}

fn environment_source(l: &Value) -> Result<&str> {
    let paths = if !l[ENV_SOURCE].is_null() {
        // 快照通过标准输入部署，只有 OpsHub 生成的快照使用保留标签。
        if l[FILES] != "-" || !l[SOURCE].is_string() || !l[ENV_FILES].is_null() {
            return Err("Compose 环境文件来源不一致，请核对原部署".into());
        }
        string(l, ENV_SOURCE)?
    } else if !l[ENV_FILES].is_null() {
        string(l, ENV_FILES)?
    } else {
        return Ok("");
    };
    if paths.is_empty() {
        return Err(INVALID.into());
    }
    environment_files(paths)?;
    Ok(paths)
}

fn numbered(files: Vec<&str>) -> String {
    files
        .into_iter()
        .enumerate()
        .map(|(i, path)| format!("{}. {path}", i + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(in crate::ops::containers) fn source_description(paths: &str, env: &str) -> Result<String> {
    let mut detail = if paths == "-" {
        "原配置来自标准输入".into()
    } else {
        numbered(source_files(paths)?)
    };
    if !env.is_empty() {
        detail.push_str("\n环境文件（按加载顺序）\n");
        detail.push_str(&numbered(environment_files(env)?));
    }
    Ok(detail)
}

fn target(c: &Value) -> Result<Value> {
    let l = labels(c);
    let project = resources::name(string(l, PROJECT)?)?;
    let service = resources::name(string(l, SERVICE)?)?;
    let dir = string(l, DIRECTORY)?;
    let files = string(l, FILES)?;
    let path = if files == "-" {
        l[SOURCE].as_str().unwrap_or("-")
    } else {
        files
    };
    if !valid_path(dir) {
        return Err("Compose 工作目录必须是有效的绝对路径".into());
    }
    source_files(path)?;
    if !string(l, "com.docker.compose.oneoff")?.eq_ignore_ascii_case("false")
        || l["com.docker.compose.container-number"] != "1"
        || c["HostConfig"]["AutoRemove"] != false
        || !l["com.docker.swarm.service.id"].is_null()
    {
        return Err("仅支持常规单副本 Compose 服务".into());
    }
    let tag = resources::image(l[TAG].as_str().unwrap_or(string(&c["Config"], "Image")?))?;
    let env_files = environment_source(l)?;
    Ok(json!({
        "project":project, "service":service, "directory":dir,
        "path":path, "envFiles":env_files, "reference":tag
    }))
}

fn validate(c: &Value, o: &Options) -> Result<()> {
    let t = target(c)?;
    if t["project"] != o.project
        || t["service"] != o.service
        || t["directory"] != o.directory
        || t["path"] != o.path
        || t["envFiles"] != o.env_files
        || cname(c)? != o.name
        || (o.path == "-") == o.text.trim().is_empty()
    {
        return Err(STALE.into());
    }
    Ok(())
}
async fn member(e: &Engine, o: &Options) -> Result<String> {
    let result = e
        .run(
            &[
                "ps",
                "-aq",
                "--no-trunc",
                "--filter",
                &format!("label={PROJECT}={}", o.project),
                "--filter",
                &format!("label={SERVICE}={}", o.service),
            ],
            &[],
        )
        .await?;
    let id = std::str::from_utf8(&result.out)
        .map_err(|_| INVALID)?
        .trim();
    check_id(id).map_err(|_| "必须恰好匹配一个服务容器，多副本或临时任务请另行部署")?;
    Ok(id.to_owned())
}

struct Version {
    body: Vec<u8>,
    hash: String,
    image: String,
    health: bool,
}
struct Rollout {
    old: Value,
    before: Version,
    after: Version,
    preview: Value,
}

async fn plan(e: &Engine, o: &Options, old: Value, rollback: bool) -> Result<Rollout> {
    validate(&old, o)?;
    if old["Id"] != member(e, o).await? {
        return Err(STALE.into());
    }
    if state(&old)? != "running" && !(rollback && matches!(state(&old)?, "created" | "exited")) {
        return Err("请选择正在运行的服务，或对已退出的版本执行回滚".into());
    }
    let l = labels(&old);
    let current = digest(string(&old, "Image")?)?;
    let tag = string(&target(&old)?, "reference")?.to_owned();
    let (image, reference) = if rollback {
        let previous = l[PRIOR].as_str().ok_or("未找到由 OpsHub 记录的上一版本")?;
        (digest(previous)?, resources::image(string(l, PRIOR_TAG)?)?)
    } else {
        let name = resources::image(&o.image)?;
        (name, name)
    };
    // 两个版本都必须可在目标引擎上按 ID 使用。不得以已变更的同名标签回退。
    let base = inspect_image(e, current)
        .await
        .map_err(|_| "当前镜像已丢失，无法保证恢复")?;
    let dest = inspect_image(e, image).await.map_err(|_| {
        if rollback {
            "旧镜像不存在，请先恢复原镜像"
        } else {
            "目标镜像不可用，请先拉取或检查镜像名"
        }
    })?;
    let pinned = string(&dest, "Id")?;
    if base["Id"] != current || (rollback && pinned != image) {
        return Err(STALE.into());
    }
    if pinned == current {
        return Err("目标与当前镜像 ID 相同，无需替换服务".into());
    }
    bindings(&old, &dest["Config"])?;
    let mut model = model::load(e, o, &old).await?;
    model::bind_existing(&mut model, o, &old)?;
    let mut now = describe(&old)?;
    now["image"] = json!(tag);
    let mut next = now.clone();
    next["id"] = Value::Null;
    next["digest"] = json!(pinned);
    next["image"] = json!(reference);
    let svc = &model["services"][&o.service];
    // 仅返回变化类别。启动参数、账号和环境值始终留在后端。
    let mut changes = Vec::new();
    for (key, field, label) in [
        ("command", "Cmd", "启动命令"),
        ("entrypoint", "Entrypoint", "入口程序"),
        ("user", "User", "运行用户"),
        ("working_dir", "WorkingDir", "工作目录"),
        ("healthcheck", "Healthcheck", "健康检查"),
    ] {
        if svc[key].is_null() && base["Config"][field] != dest["Config"][field] {
            changes.push(label);
        }
    }
    let mut vars = env(&dest["Config"])?;
    let mut original = env(&base["Config"])?;
    let mut defaults = vars.clone();
    if let Some(values) = svc["environment"].as_object() {
        for (name, value) in values {
            defaults.remove(name);
            original.remove(name);
            if value.is_null() {
                vars.remove(name);
            } else {
                vars.insert(name.clone(), String::new());
            }
        }
    }
    if defaults != original {
        changes.push("默认环境变量");
    }
    next["variables"] = json!(vars.len());
    let health = if svc["healthcheck"].is_null() {
        has_health(&dest["Config"])
    } else {
        has_health(&old["Config"])
    };
    next["health"] = json!(health);
    let prior = if l[PRIOR].is_string() {
        digest(string(l, PRIOR)?)?;
        resources::image(string(l, PRIOR_TAG)?)?;
        json!({"digest":l[PRIOR],"image":l[PRIOR_TAG]})
    } else {
        Value::Null
    };
    let before = model::version(e, o, &model, &now, &prior).await?;
    let after = model::version(e, o, &model, &next, &now).await?;
    let revision = fingerprint(json!([
        snapshot(&old),
        model,
        now,
        next,
        rollback,
        before.hash,
        after.hash
    ]));
    let preview = json!({"current":now,"next":next,"rollback":rollback,"revision":revision,"changes":changes});
    Ok(Rollout {
        old,
        before,
        after,
        preview,
    })
}

pub(in crate::ops::containers) async fn run(
    e: &Engine,
    action: &str,
    id: &str,
    o: &Options,
    journal: Option<&Journal<'_>>,
) -> Result<Value> {
    let old = inspect_container(e, id).await?;
    if action == "composeTarget" {
        return target(&old);
    }
    if action == "composeCompare" {
        return comparison::compare(e, o, &old).await;
    }
    let rollback = matches!(action, "composeRollbackPreview" | "composeRollback");
    let plan = plan(e, o, old, rollback).await?;
    if matches!(action, "composeUpdatePreview" | "composeRollbackPreview") {
        return Ok(plan.preview);
    }
    if plan.preview["revision"] != o.revision
        || o.ids.len() != 2
        || o.ids[0] != plan.before.image[7..]
        || o.ids[1] != plan.after.image[7..]
        || (rollback && !o.image.is_empty())
    {
        return Err(STALE.into());
    }
    let record = journal.map(|j| j.begin(&plan.preview)).transpose()?;
    recorded(record, apply(e, o, id, plan)).await
}

async fn replaced(e: &Engine, o: &Options, version: &Version) -> Result<String> {
    let id = member(e, o).await?;
    let c = inspect_container(e, &id).await?;
    validate(&c, o)?;
    if c["Image"] != version.image || labels(&c)[HASH] != version.hash {
        return Err(UNCERTAIN.into());
    }
    Ok(id)
}

async fn apply(e: &Engine, o: &Options, id: &str, plan: Rollout) -> Result<Value> {
    if member(e, o).await? != id
        || snapshot(&inspect_container(e, id).await?) != snapshot(&plan.old)
    {
        return Err(STALE.into());
    }
    let launched = model::deploy(e, o, &plan.after).await;
    // CLI 报错时可能已替换容器。只在能核实新容器身份后补偿，连接中断时不重放。
    let active = match replaced(e, o, &plan.after).await {
        Ok(found) => found,
        Err(_) => {
            if member(e, o).await.is_ok_and(|s| s == id)
                && inspect_container(e, id)
                    .await
                    .is_ok_and(|v| snapshot(&v) == snapshot(&plan.old))
            {
                return Err("Compose 未切换服务，原容器保持不变，请核对配置和 CLI 版本".into());
            }
            return Err(UNCERTAIN.into());
        }
    };
    let check = match launched {
        Ok(()) => switch::healthy(e, &active, plan.after.health).await,
        Err(_) => Err("新容器启动失败".into()),
    };
    if replaced(e, o, &plan.after).await.as_deref() != Ok(&active) {
        return Err(UNCERTAIN.into());
    }
    if check.is_ok() {
        return Ok(json!({"created":active}));
    }
    let recovery = async {
        model::deploy(e, o, &plan.before).await?;
        let restored = replaced(e, o, &plan.before).await?;
        switch::healthy(e, &restored, plan.before.health).await?;
        if replaced(e, o, &plan.before).await? != restored {
            return Err(STALE.to_owned());
        }
        Ok(
            json!({"failed":true,"created":restored,"error":"新版本启动或健康验证失败，已用切换前的镜像和配置重建服务并通过验证。请核对业务和卷数据。"}),
        )
    };
    recovery
        .await
        .map_err(|_| "服务切换失败，未能确认旧版本恢复，请立即核对该服务状态和日志".into())
}

// 快照经标准输入提交后，compose ls 可能只返回 "-"。仅在所有来源一致时
// 恢复已记录的路径，让原「打开配置」入口仍然可用，实际读写继续走路径确认。
pub(in crate::ops::containers) async fn resolve_sources(
    e: &Engine,
    projects: &mut [Value],
) -> Result<()> {
    if !projects.iter().any(|p| {
        p["ConfigFiles"]
            .as_str()
            .is_some_and(|v| v.split(',').any(|s| s == "-"))
    }) {
        return Ok(());
    }
    const FORMAT: &str = r#"[{{json (.Label "com.docker.compose.project")}},{{json (.Label "io.opshub.compose.source")}}]"#;
    let out = e
        .run(
            &[
                "ps",
                "-a",
                "--filter",
                &format!("label={SOURCE}"),
                "--format",
                FORMAT,
            ],
            &[],
        )
        .await?;
    let mut by_project: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    for line in std::str::from_utf8(&out.out).map_err(|_| INVALID)?.lines() {
        let [name, file]: [String; 2] = serde_json::from_str(line).map_err(|_| INVALID)?;
        by_project.entry(name).or_default().insert(file);
    }
    for p in projects {
        let Some(paths) = by_project.get(string(p, "Name")?) else {
            continue;
        };
        let Some(files) = paths
            .first()
            .filter(|s| paths.len() == 1 && s.as_str() != "-" && source_files(s).is_ok())
        else {
            continue;
        };
        // 其他服务可能仍指向原配置。仅在其余路径与整组来源一致时替换 "-"。
        if let Some(raw) = p["ConfigFiles"].as_str() {
            let actual: Vec<_> = raw.split(',').filter(|s| *s != "-").collect();
            if actual.is_empty() || actual.iter().copied().eq(files.split(',')) {
                p["ConfigFiles"] = json!(files);
            }
        }
    }
    Ok(())
}
