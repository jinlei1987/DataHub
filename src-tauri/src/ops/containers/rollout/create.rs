//! 通过现有 Docker CLI 和 SSH 传输 JSON。配置只写入标准输入，不把参数、环境变量或标签放进命令行。
use super::*;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{body::Bytes, client::conn::http1, Request};
use hyper_util::rt::TokioIo;

const UNKNOWN: &str = "候选容器创建结果未确认，原服务未停。请刷新核对 Docker 状态";

// 只开放固定的创建端点，不接受来自前端的请求路径和容器参数。
pub(super) async fn candidate(e: &Engine, temp: &str, config: &Value) -> Result<String> {
    resources::name(temp)?;
    let version = e
        .run(&["version", "--format", "{{.Server.APIVersion}}"], &[])
        .await?;
    let version = std::str::from_utf8(&version.out)
        .ok()
        .and_then(|s| s.trim().strip_prefix("1."))
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|n| *n >= 44)
        .ok_or("需要 Docker Engine API 1.44 或更高版本")?;
    let body = serde_json::to_vec(config).map_err(|_| INVALID)?;
    let req = Request::post(format!("/v1.{version}/containers/create?name={temp}"))
        .header("Host", "localhost")
        .header("Connection", "close")
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .map_err(|_| INVALID)?;
    let (io, bridge) = tokio::io::duplex(65536);
    let (input, output) = tokio::io::split(bridge);
    let transport = e.pipe(&["system", "dial-stdio"], input, output, 1024 * 1024, 40);
    let client = async move {
        let (mut sender, connection) = http1::handshake(TokioIo::new(io))
            .await
            .map_err(|_| UNKNOWN)?;
        let read = async move {
            let response = sender.send_request(req).await.map_err(|_| UNKNOWN)?;
            if response.status() != 201 {
                return Err("Docker 拒绝创建候选容器，请核对挂载、镜像和网络配置".to_owned());
            }
            let bytes = Limited::new(response.into_body(), 1024 * 1024)
                .collect()
                .await
                .map_err(|_| UNKNOWN)?
                .to_bytes();
            let data: Value = serde_json::from_slice(&bytes).map_err(|_| UNKNOWN)?;
            let id = data["Id"].as_str().ok_or(UNKNOWN)?;
            check_id(id)?;
            if data["Warnings"].as_array().is_some_and(|v| !v.is_empty()) {
                return Err(format!(
                    "引擎返回配置警告，原服务未停，请检查候选容器 {temp}"
                ));
            }
            Ok(id.to_owned())
        };
        tokio::pin!(read);
        tokio::select! {
            result=&mut read=>result,
            _=connection=>read.await,
        }
    };
    // 等待完整响应后才结束请求写端，防止远端 CLI 因提前 EOF 中断创建。
    tokio::select! {
        result=client=>result,
        _=transport=>Err(UNKNOWN.into()),
    }
}
