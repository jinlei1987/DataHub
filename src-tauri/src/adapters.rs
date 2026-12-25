use crate::model::Profile;
use futures_util::TryStreamExt;
use mongodb::{
    bson::{doc, Document},
    options::{ClientOptions, Credential, Tls, TlsOptions},
};
use serde_json::{json, Value};
use std::{path::Path, process::Stdio};
use tokio::{io::AsyncWriteExt, process::Command};
type Result<T> = std::result::Result<T, String>;

pub async fn jdbc(
    svc: &crate::service::Service,
    p: &Profile,
    password: &str,
    action: &str,
    text: &str,
) -> Result<Value> {
    jdbc_payload(svc, p, password, action, json!({"text":text})).await
}
pub async fn jdbc_payload(
    svc: &crate::service::Service,
    p: &Profile,
    password: &str,
    action: &str,
    mut payload: Value,
) -> Result<Value> {
    let _lease = svc.drivers.access.read().await;
    let driver = svc.resolve_driver(p)?;
    let (mut target, _tunnel) = svc.route(p).await?;
    target.port = target.resolved_port().await?;
    target.bastion = None;
    payload["profile"] = json!(target);
    payload["password"] = json!(password);
    payload["action"] = json!(action);
    if let Some(class) = driver.class {
        payload["driverClass"] = json!(class);
    }
    bridge(&svc.root, Some(&driver.file), payload).await
}

pub(crate) fn java(dir: &Path, file: Option<&Path>, class: &str) -> Result<Command> {
    let classpath = std::env::join_paths(
        std::iter::once(dir.join("lib").join("*")).chain(file.map(Path::to_path_buf)),
    )
    .map_err(|_| "驱动路径不合法")?;
    let mut command =
        Command::new(
            dir.join("runtime/bin")
                .join(if cfg!(windows) { "java.exe" } else { "java" }),
        );
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
        .args([
            "-Xmx192m",
            "-Djava.awt.headless=true",
            "-Dfile.encoding=UTF-8",
            "-cp",
        ])
        .arg(classpath)
        .arg(class)
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS")
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(command)
}

pub async fn bridge(dir: &Path, file: Option<&Path>, payload: Value) -> Result<Value> {
    let mut proc = java(dir, file, "dev.datahub.jdbc.Bridge")?
        .spawn()
        .map_err(|_| "未能启动内置 Java 服务")?;
    let mut input = proc.stdin.take().ok_or("JDBC 服务不可用")?;
    input
        .write_all(payload.to_string().as_bytes())
        .await
        .map_err(|_| "无法发送 JDBC 请求")?;
    drop(input);
    let out = proc
        .wait_with_output()
        .await
        .map_err(|_| "JDBC 服务异常退出")?;
    let value: Value = serde_json::from_slice(&out.stdout).map_err(|_| "JDBC 响应无效")?;
    if let Some(error) = value["error"].as_str() {
        return Err(error.into());
    }
    Ok(value)
}

pub async fn redis_request(
    svc: &crate::service::Service,
    p: &Profile,
    password: &str,
    action: &str,
    text: &str,
) -> Result<Value> {
    let (mut conn, _lease) = redis_connection(svc, p, password).await?;
    let fail = "Redis 操作失败，请检查命令权限";
    if action == "test" {
        redis::cmd("PING")
            .query_async::<String>(&mut conn)
            .await
            .map_err(|_| fail)?;
        return Ok(json!({"version":"Redis"}));
    }
    let pattern = if text.is_empty() { "*" } else { text };
    let (mut cursor, mut keys) = (0u64, Vec::<String>::new());
    for _ in 0..8 {
        let (next, batch): (u64, Vec<Vec<u8>>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(80)
            .query_async(&mut conn)
            .await
            .map_err(|_| fail)?;
        cursor = next;
        keys.extend(batch.iter().map(|k| String::from_utf8_lossy(k).to_string()));
        if cursor == 0 || keys.len() >= 500 {
            break;
        }
    }
    keys.sort();
    keys.dedup();
    let more = cursor != 0 || keys.len() > 500;
    keys.truncate(500);
    if action == "catalog" {
        return Ok(json!({"version":"Redis","objects":keys}));
    }
    Ok(
        json!({"columns":["Key"],"rows":keys.into_iter().map(|k|vec![k]).collect::<Vec<_>>(),"more":more}),
    )
}

pub async fn mongo_request(p: &Profile, password: &str, action: &str, text: &str) -> Result<Value> {
    let mut options =
        ClientOptions::parse(format!("mongodb://{}:{}", p.host, p.resolved_port().await?))
            .await
            .map_err(|_| "MongoDB 地址无效")?;
    options.direct_connection = Some(true);
    options.server_selection_timeout = Some(std::time::Duration::from_secs(5));
    if p.tls {
        options.tls = Some(Tls::Enabled(TlsOptions::default()))
    }
    if !p.username.is_empty() {
        options.credential = Some(
            Credential::builder()
                .username(p.username.clone())
                .password(password.to_owned())
                .source(if p.server.is_empty() {
                    "admin".into()
                } else {
                    p.server.clone()
                })
                .build(),
        );
    }
    let client = mongodb::Client::with_options(options).map_err(|_| "MongoDB 参数无效")?;
    let db = client.database(&p.database);
    let fail = "MongoDB 请求失败，请检查地址、认证库和访问权限";
    if action == "test" {
        db.run_command(doc! {"ping":1}).await.map_err(|_| fail)?;
        return Ok(json!({"version":"MongoDB"}));
    }
    if action == "catalog" {
        let names = db.list_collection_names().await.map_err(|_| fail)?;
        return Ok(json!({"objects":names,"version":"MongoDB"}));
    }
    let opts: Value = if action == "mongo_page" {
        serde_json::from_str(text).map_err(|_| "查询参数错误")?
    } else {
        Value::Null
    };
    let text = opts["text"].as_str().unwrap_or(text);
    let (name, filter) = text.trim().split_once('\n').unwrap_or((text.trim(), "{}"));
    if name.is_empty() || name.contains('\0') {
        return Err("第一行请输入集合名，其余行填写 JSON 条件".into());
    }
    let filter: Document = serde_json::from_str(filter).map_err(|_| "筛选条件必须是 JSON 对象")?;
    if !safe_filter(&mongodb::bson::Bson::Document(filter.clone())) {
        return Err("禁止执行脚本和写入操作".into());
    }
    let collection = db.collection::<Document>(name);
    if action == "mongo_indexes" {
        let mut indexes = collection.list_indexes().await.map_err(|_| fail)?;
        let mut keys = vec![];
        while let Some(index) = indexes.try_next().await.map_err(|_| fail)? {
            keys.push(index.keys.to_string())
        }
        return Ok(json!({"indexes":keys}));
    }
    let skip = opts["skip"].as_u64().unwrap_or(0);
    let size = opts["size"].as_u64().unwrap_or(100);
    if !(1..=500).contains(&size) || skip > 10_000_000 {
        return Err("分页参数不合法".into());
    }
    let mut sort = Document::new();
    let mut projection = Document::new();
    for (key, doc) in [("sort", &mut sort), ("projection", &mut projection)] {
        if let Some(obj) = opts[key].as_object() {
            for (k, v) in obj {
                if k.is_empty() || k.contains(['$', '\0']) || k.len() > 256 {
                    return Err("字段名无效".into());
                }
                let n = v.as_i64().ok_or("排序和投影值必须为数字")?;
                if !(if key == "sort" {
                    n == 1 || n == -1
                } else {
                    n == 1 || n == 0
                }) {
                    return Err("投影仅允许 0/1，排序仅允许 1/-1".into());
                }
                doc.insert(k, n as i32);
            }
        }
    }
    if !sort.contains_key("_id") {
        sort.insert("_id", 1);
    }
    let mut cursor = collection
        .find(filter)
        .sort(sort)
        .projection(projection)
        .skip(skip)
        .limit((size + 1) as i64)
        .batch_size(20)
        .await
        .map_err(|_| fail)?;
    let mut rows = vec![];
    let mut bytes = 0;
    let mut more = false;
    while let Some(mut row) = cursor.try_next().await.map_err(|_| fail)? {
        if rows.len() == size as usize {
            more = true;
            break;
        }
        let id = row.remove("_id").map(|i| i.to_string()).unwrap_or_default();
        let data =
            serde_json::to_string(&mongodb::bson::Bson::Document(row).into_canonical_extjson())
                .map_err(|_| "文档格式错误")?;
        bytes += data.len();
        if bytes > 2_000_000 {
            return Err("文档体积过大，请缩小范围".into());
        }
        rows.push(vec![id, data]);
    }
    Ok(json!({"columns":["_id","文档"],"rows":rows,"more":more,"stable":true}))
}

pub async fn redis_connection(
    svc: &crate::service::Service,
    p: &Profile,
    password: &str,
) -> Result<(
    redis::aio::MultiplexedConnection,
    Option<crate::ops::tunnel::Lease>,
)> {
    let (p, lease) = svc.route(p).await?;
    let mut url = url::Url::parse(&format!(
        "{}://{}:{}/{}",
        if p.tls { "rediss" } else { "redis" },
        p.host,
        p.resolved_port().await?,
        p.database
    ))
    .map_err(|_| "Redis 地址无效")?;
    if !p.username.is_empty() {
        url.set_username(&p.username).map_err(|_| "用户名无效")?;
    }
    if !password.is_empty() {
        url.set_password(Some(password)).map_err(|_| "密码不可用")?;
    }
    let client = redis::Client::open(url.as_str()).map_err(|_| "Redis 参数无效")?;
    let conn = client
        .get_multiplexed_async_connection()
        .await
        .map_err(|_| "Redis 连接失败，请检查地址、数据库和认证信息")?;
    Ok((conn, lease))
}

fn safe_filter(value: &mongodb::bson::Bson) -> bool {
    use mongodb::bson::Bson;
    match value {
        Bson::Document(doc) => doc.iter().all(|(k, v)| {
            !matches!(
                k.as_str(),
                "$where" | "$function" | "$accumulator" | "$out" | "$merge"
            ) && safe_filter(v)
        }),
        Bson::Array(values) => values.iter().all(safe_filter),
        Bson::JavaScriptCode(_) | Bson::JavaScriptCodeWithScope(_) => false,
        _ => true,
    }
}
