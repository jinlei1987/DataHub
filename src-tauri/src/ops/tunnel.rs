//! 每次数据库操作借用已验证的 SSH 传输，临时监听器和转发通道随请求释放。
use super::{engine::Engine, managed::Transport, Asset, Result};
use crate::{model::Profile, service::Service};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    task::{JoinHandle, JoinSet},
    time::timeout,
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    pub project: String,
    pub id: String,
    pub fingerprint: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub target_id: Option<String>,
}
impl Route {
    pub fn check_project(&self, project: &str) -> Result<()> {
        if self.project
            != (if project == "builtin:demo" {
                ""
            } else {
                project
            })
        {
            return Err("请先更换或取消原项目的 SSH 隧道".into());
        }
        Ok(())
    }
    fn check(&self, a: &Asset, env: &str) -> Result<()> {
        self.check_project(&a.project)?;
        if a.env != env
            || a.kind != "ssh"
            || self.id != a.id
            || self.host != a.host
            || self.port != a.port
            || self.user != a.user
            || self.target_id.as_deref() != a.bastion.as_ref().map(|b| b.target_id.as_str())
            || self.fingerprint.is_empty()
            || !a
                .ssh
                .as_ref()
                .is_some_and(|s| s.fingerprint == self.fingerprint)
        {
            return Err("SSH 主机身份或环境已变化，请重新选择并验证".into());
        }
        Ok(())
    }
}
pub struct Lease(JoinHandle<()>);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.abort();
    }
}
const ERROR: &str = "SSH 隧道不可用，请检查转发权限和数据库地址";
async fn forward(client: Arc<Transport>, host: String, port: u16) -> Result<(u16, Lease)> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| ERROR)?;
    let local = listener.local_addr().map_err(|_| ERROR)?.port();
    let job = tokio::spawn(async move {
        let mut running = JoinSet::new();
        loop {
            tokio::select! {
                _=running.join_next(), if !running.is_empty()=>{},
                incoming=listener.accept(), if running.len()<8=>{
                    let Ok((mut stream,peer))=incoming else{break};
                    let client=client.clone();
                    let host=host.clone();
                    running.spawn(async move{
                        if let Ok(Ok(channel))=timeout(Duration::from_secs(8),client.channel_open_direct_tcpip(host,port.into(),"127.0.0.1",peer.port().into())).await{
                            let _=tokio::io::copy_bidirectional(&mut stream,&mut channel.into_stream()).await;
                        }
                    });
                }
            }
        }
    });
    Ok((local, Lease(job)))
}
impl Service {
    pub async fn route(&self, p: &Profile) -> Result<(Profile, Option<Lease>)> {
        let mut target = p.clone();
        let Some(_) = target.tunnel.take() else {
            return Ok((target, None));
        };
        let client = self.tunnel_client(p).await?;
        let (port, lease) = forward(client, p.host.clone(), p.port).await?;
        target.host = "127.0.0.1".into();
        target.port = port;
        Ok((target, Some(lease)))
    }
    pub(crate) async fn tunnel_client(&self, p: &Profile) -> Result<Arc<Transport>> {
        let route = p.tunnel.as_ref().ok_or(ERROR)?;
        p.validate()?;
        let a = self.db.asset(&route.id, "ssh")?;
        route.check(&a, &p.env)?;
        if a.key_ref.is_empty()
            && a.ssh.as_ref().is_some_and(|cfg| cfg.mode == "password")
            && self.links.matching(&a)?.is_none()
        {
            return Err("请先登录对应 SSH 主机并保持终端在线，或在主机设置中长期记住密码".into());
        }
        let Engine::Managed(client) = timeout(
            Duration::from_secs(15),
            self.pool.open(Some(&a), &self.links, String::new()),
        )
        .await
        .map_err(|_| ERROR)??
        else {
            return Err(ERROR.into());
        };
        Ok(client)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::managed;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    #[ignore = "仅通过隔离 SSH fixture 测试"]
    async fn ssh_fixture_tunnel() {
        let (mut a, secret, dir) = managed::tests::fixture();
        let mut service = crate::tests::service();
        service.db.0 = dir.join("tunnel.sqlite");
        service.db.init().unwrap();
        service.db.init_ops().unwrap();
        a.id = uuid::Uuid::new_v4().to_string();
        a.project = "builtin:demo".into();
        service.db.store_asset(&mut a, None).unwrap();
        let route = Route {
            project: a.project.clone(),
            id: a.id.clone(),
            host: a.host.clone(),
            port: a.port,
            user: a.user.clone(),
            fingerprint: a.ssh.as_ref().unwrap().fingerprint.clone(),
            target_id: None,
        };
        route.check(&a, "dev").unwrap();
        assert!(route.check(&a, "prod").is_err());
        assert!(route.check_project("other").is_err());
        let client = Arc::new(managed::connect(a.clone(), secret).await.unwrap().0);
        let session = uuid::Uuid::new_v4().to_string();
        managed::terminal(
            service.links.clone(),
            a,
            client.clone(),
            session,
            [80, 24],
            tauri::ipc::Channel::new(|_| Ok(())),
            None,
        )
        .await
        .unwrap();
        let db = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let mut profile = Profile {
            kind: "postgres".into(),
            name: "test".into(),
            env: "dev".into(),
            host: "127.0.0.1".into(),
            port: db.local_addr().unwrap().port(),
            tunnel: Some(route),
            ..Default::default()
        };
        let id = service
            .db
            .insert_project(&profile, None, "builtin:demo")
            .unwrap();
        let (saved, _) = service.db.get(&id).unwrap();
        let (endpoint, lease) = service.route(&saved).await.unwrap();
        let port = endpoint.port;
        assert_ne!(port, profile.port);
        assert!(endpoint.tunnel.is_none());
        profile.env = "prod".into();
        assert!(service.route(&profile).await.is_err());
        profile.env = "dev".into();
        if let (Ok(port), Ok(pass)) = (
            std::env::var("OPSHUB_FIXTURE_PG_PORT"),
            std::env::var("OPSHUB_FIXTURE_PG_PASSWORD"),
        ) {
            profile.port = port.parse().unwrap();
            profile.database = "verify".into();
            profile.username = "postgres".into();
            let out = service
                .run(&profile, &pass, "query", "SELECT 42")
                .await
                .unwrap();
            assert_eq!(out["rows"][0][0], "42");
            let plan = service
                .run(&profile, &pass, "estimate", "SELECT 1")
                .await
                .unwrap();
            assert_eq!(plan["rows"][0][1], "Result");
            profile.name = "backup-fixture".into();
            crate::backup::check_tunnel_catalog(&service, &profile, &pass).await;
        }
        timeout(Duration::from_secs(5), async {
            let mut local = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            let (mut server, _) = db.accept().await.unwrap();
            local.write_all(b"test").await.unwrap();
            let mut buf = [0; 4];
            server.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"test");
            server.write_all(b"okay").await.unwrap();
            local.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"okay");
            drop(lease);
            assert_eq!(local.read(&mut buf).await.unwrap(), 0);
        })
        .await
        .unwrap();
    }
}
