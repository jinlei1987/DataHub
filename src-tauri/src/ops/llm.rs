use super::{Asset, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    role: String,
    content: String,
}

pub fn url(a: &Asset, chat: bool) -> Result<Url> {
    let mut u = Url::parse(&a.endpoint).map_err(|_| "请填写完整服务地址")?;
    if !matches!(u.scheme(), "http" | "https")
        || !u.has_host()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || a.endpoint.len() > 512
        || a.endpoint.chars().any(char::is_whitespace)
    {
        return Err("请填写 HTTP(S) 服务地址，不含认证信息、参数和片段".into());
    }
    let (base, tail) = match a.provider.as_str() {
        "openai" => ("v1", if chat { "chat/completions" } else { "models" }),
        "ollama" => ("api", if chat { "chat" } else { "tags" }),
        _ => return Err("接口类型无效".into()),
    };
    let prefix = u.path().trim_end_matches('/');
    let path = if prefix.is_empty() || (base == "api" && !prefix.ends_with("/api")) {
        format!("{prefix}/{base}/{tail}")
    } else {
        format!("{prefix}/{tail}")
    };
    u.set_path(&path);
    Ok(u)
}
pub fn allow_key(u: &Url) -> bool {
    u.scheme() == "https" || matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}
pub async fn request(a: &Asset, key: &str, model: &str, messages: &[Message]) -> Result<Value> {
    let chat = !messages.is_empty();
    let mut u = url(a, chat)?;
    if !key.is_empty() && !allow_key(&u) {
        return Err("携带 API Key 的远程接口需使用 HTTPS".into());
    }
    if chat
        && (model.trim().is_empty()
            || model.len() > 160
            || messages.len() > 31
            || messages.len().is_multiple_of(2)
            || messages.iter().enumerate().any(|(i, m)| {
                m.role != if i % 2 == 0 { "user" } else { "assistant" }
                    || m.content.trim().is_empty()
                    || m.content.len() > 65536
            })
            || messages.iter().map(|m| m.content.len()).sum::<usize>() > 262144)
    {
        return Err("请检查模型名或对话长度，尝试清空后再发送".into());
    }
    let mut builder = reqwest::Client::builder();
    if let Some(b) = &a.bastion {
        a.check()?;
        u.set_port(Some(b.resolve(&a.provider).await?))
            .map_err(|_| "无法设置堡垒机端口")?;
        builder = builder.no_proxy();
    }
    let client = builder
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(if chat { 120 } else { 18 }))
        .build()
        .map_err(|_| "无法初始化模型客户端")?;
    // 只接收手动发送的对话，不读取工作区内容或向模型提供工具。
    let mut req = if chat {
        client
            .post(u)
            .json(&json!({"model":model,"messages":messages,"stream":false}))
    } else {
        client.get(u)
    };
    if !key.is_empty() {
        req = req.bearer_auth(key)
    }
    let mut resp = req.send().await.map_err(|e| {
        if e.is_timeout() {
            "模型请求超时"
        } else {
            "无法连接，请检查地址、网络与证书"
        }
    })?;
    if !resp.status().is_success() {
        return Err(format!(
            "接口返回 HTTP {}，请检查地址、密钥和模型权限",
            resp.status().as_u16()
        ));
    }
    let mut body = Vec::new();
    while let Some(part) = resp.chunk().await.map_err(|_| "响应中断")? {
        if body.len() + part.len() > 4 * 1024 * 1024 {
            return Err("模型响应超过 4 MiB".into());
        }
        body.extend_from_slice(&part)
    }
    let data: Value = serde_json::from_slice(&body).map_err(|_| "接口响应格式不正确")?;
    let open = a.provider == "openai";
    if chat {
        let text = data
            .pointer(if open {
                "/choices/0/message/content"
            } else {
                "/message/content"
            })
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("没有收到文本回复")?;
        if text.len() > 65536 {
            return Err("回复超过 64 KiB，请缩短问题".into());
        }
        return Ok(json!({"reply":text}));
    }
    let rows = data[if open { "data" } else { "models" }]
        .as_array()
        .ok_or("没有收到模型列表，检查接口类型或手动输入模型名")?;
    let names: Vec<_> = rows
        .iter()
        .filter_map(|m| m[if open { "id" } else { "name" }].as_str())
        .filter(|s| !s.is_empty() && s.len() <= 160)
        .take(1000)
        .collect();
    Ok(json!({"models":names}))
}
