//! 仅在当前应用实例中复用已授权读取的 SSH 凭据，不保存表单临时输入。
use super::{reusable, Asset, Result, LOST, STORE};
use crate::project_keys;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::OnceCell;
use zeroize::Zeroizing;

struct Entry {
    host: Asset,
    value: OnceCell<Result<Zeroizing<String>>>,
}

#[derive(Default)]
pub(super) struct Remembered(Mutex<HashMap<String, Arc<Entry>>>);

fn read(project: &str, key: String) -> Result<Zeroizing<String>> {
    let bytes = project_keys::get(project, STORE, &key)
        .map_err(|_| "项目凭据不可用，请编辑主机并重新输入")?;
    String::from_utf8(bytes)
        .map(Zeroizing::new)
        .map_err(|_| "无法读取 SSH 凭据".into())
}

impl Remembered {
    pub(super) async fn password(&self, host: &Asset, input: String) -> Result<String> {
        if !input.is_empty() || host.key_ref.is_empty() {
            return Ok(input);
        }
        let project = host.project.clone();
        self.load(host, move |key| read(&project, key)).await
    }

    async fn load(
        &self,
        host: &Asset,
        reader: impl FnOnce(String) -> Result<Zeroizing<String>> + Send + 'static,
    ) -> Result<String> {
        if host.id.is_empty()
            || host.kind != "ssh"
            || host.key_ref.is_empty()
            || !host
                .ssh
                .as_ref()
                .is_some_and(|o| o.remember && !o.fingerprint.is_empty())
        {
            return Err("请编辑 SSH 主机并重新验证凭据".into());
        }
        // 只在登记时持锁。并发打开终端和 Docker 等待同一次系统授权，其他主机不受影响。
        let entry = {
            let mut entries = self.0.lock().map_err(|_| LOST)?;
            if entries
                .get(&host.id)
                .is_some_and(|e| !reusable(&e.host, host))
            {
                entries.remove(&host.id);
            }
            entries
                .entry(host.id.clone())
                .or_insert_with(|| {
                    Arc::new(Entry {
                        host: host.clone(),
                        value: OnceCell::new(),
                    })
                })
                .clone()
        };
        let value = entry
            .value
            .get_or_init(|| async {
                let key = host.key_ref.clone();
                tokio::task::spawn_blocking(move || reader(key))
                    .await
                    .map_err(|_| "无法读取 SSH 凭据")?
            })
            .await;
        // 授权被取消或等待期间更换过凭据时，不让旧请求覆盖或使用新条目。
        let mut entries = self.0.lock().map_err(|_| LOST)?;
        let current = entries
            .get(&host.id)
            .is_some_and(|e| Arc::ptr_eq(e, &entry));
        match value {
            Ok(password) if current => Ok(password.to_string()),
            Ok(_) => Err("SSH 凭据已变化，请重新连接".into()),
            Err(error) => {
                if current {
                    entries.remove(&host.id);
                }
                Err(error.clone())
            }
        }
    }

    pub(super) fn forget(&self, host: &Asset) {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if entries
            .get(&host.id)
            .is_some_and(|e| reusable(&e.host, host))
        {
            entries.remove(&host.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::managed::{Links, Options};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn host() -> Asset {
        Asset {
            id: "fixture".into(),
            kind: "ssh".into(),
            key_ref: "first".into(),
            ssh: Some(Options {
                remember: true,
                mode: "password".into(),
                fingerprint: "pin".into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn concurrent_reads_share_one_unlock_and_temporary_input_is_not_saved() {
        let cache = Remembered::default();
        let a = host();
        let reads = Arc::new(AtomicUsize::new(0));
        let open = || {
            let counter = reads.clone();
            cache.load(&a, move |key| {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(Zeroizing::new(key))
            })
        };
        let (first, second, third) = tokio::join!(open(), open(), open());
        for result in [first, second, third] {
            assert_eq!(result.unwrap(), "first");
        }
        assert_eq!(
            cache.password(&a, "temporary".into()).await.unwrap(),
            "temporary"
        );
        assert_eq!(open().await.unwrap(), "first");
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        cache.forget(&a);
        assert!(cache.0.lock().unwrap().is_empty());
        let mut temporary = a.clone();
        temporary.key_ref.clear();
        assert!(cache
            .password(&temporary, String::new())
            .await
            .unwrap()
            .is_empty());
        assert!(cache.0.lock().unwrap().is_empty());
        assert!(open().await.is_ok());
        assert_eq!(reads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn denied_reads_retry_and_credentials_are_bound_to_the_saved_identity() {
        let cache = Remembered::default();
        let mut a = host();
        a.ssh.as_mut().unwrap().remember = false;
        assert!(cache.load(&a, |_| panic!()).await.is_err());
        a.ssh.as_mut().unwrap().remember = true;
        assert!(cache.load(&a, |_| Err("cancel".into())).await.is_err());
        cache.load(&a, |key| Ok(Zeroizing::new(key))).await.unwrap();
        let mut next = a.clone();
        next.key_ref = "replacement".into();
        assert_eq!(
            cache
                .load(&next, |key| Ok(Zeroizing::new(key)))
                .await
                .unwrap(),
            "replacement"
        );
        cache.forget(&a);
        assert_eq!(
            cache.load(&next, |_| panic!()).await.unwrap(),
            "replacement"
        );
        for field in ["project", "env", "user", "pin"] {
            let mut changed = next.clone();
            match field {
                "project" => changed.project.push('x'),
                "env" => changed.env.push('x'),
                "user" => changed.user.push('x'),
                _ => changed.ssh.as_mut().unwrap().fingerprint.push('x'),
            }
            assert!(cache
                .load(&changed, |_| Err("new identity".into()))
                .await
                .is_err());
            cache
                .load(&next, |key| Ok(Zeroizing::new(key)))
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn forget_while_unlocking_discards_late_password() {
        let cache = Remembered::default();
        let a = host();
        let (ready, waiting) = tokio::sync::oneshot::channel();
        let (release, blocked) = tokio::sync::oneshot::channel();
        let load = cache.load(&a, move |key| {
            ready.send(()).unwrap();
            blocked.blocking_recv().unwrap();
            Ok(Zeroizing::new(key))
        });
        let (result, _) = tokio::join!(load, async {
            waiting.await.unwrap();
            cache.forget(&a);
            release.send(()).unwrap();
        });
        assert!(result.is_err());
        assert!(cache.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore]
    async fn ssh_fixture_shared_login_and_rejected_password() {
        let (mut a, password, _) = crate::ops::managed::tests::fixture();
        a.id = uuid::Uuid::new_v4().to_string();
        a.key_ref = uuid::Uuid::new_v4().to_string();
        a.ssh.as_mut().unwrap().remember = true;
        let links = Links::default();
        links
            .passwords
            .load(&a, move |_| Ok(Zeroizing::new(password)))
            .await
            .unwrap();
        let docker = crate::ops::engine::Pool::default();
        let (ssh, engine) = tokio::join!(
            links.login(&a, String::new()),
            docker.open(Some(&a), &links, String::new())
        );
        assert!(ssh.is_ok() && engine.is_ok());
        links.forget(&a);
        links
            .passwords
            .load(&a, |_| Ok(Zeroizing::new("incorrect".into())))
            .await
            .unwrap();
        assert!(
            matches!(links.login(&a, String::new()).await, Err(e) if e == super::super::DENIED)
        );
        assert!(links.passwords.0.lock().unwrap().is_empty());
    }
}
