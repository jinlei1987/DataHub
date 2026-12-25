//! 仅在用户主动导入旧版凭据时访问系统存储。
#[derive(Debug, PartialEq)]
pub enum Error {
    Missing,
    Access,
}
type Result<T> = std::result::Result<T, Error>;

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use security_framework::passwords;
    pub fn get_generic_password(service: &str, id: &str) -> Result<Vec<u8>> {
        passwords::get_generic_password(service, id).map_err(|e| {
            if e.code() == -25300 {
                Error::Missing
            } else {
                Error::Access
            }
        })
    }
    #[cfg(all(test, windows))]
    pub fn set_generic_password(service: &str, id: &str, bytes: &[u8]) -> Result<()> {
        passwords::set_generic_password(service, id, bytes).map_err(|_| Error::Access)
    }
    #[cfg(all(test, windows))]
    pub fn delete_generic_password(service: &str, id: &str) -> Result<()> {
        passwords::delete_generic_password(service, id).map_err(|_| Error::Access)
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use keyring::Entry;
    fn entry(service: &str, id: &str) -> Result<Entry> {
        Entry::new(service, id).map_err(|_| Error::Access)
    }
    pub fn get_generic_password(service: &str, id: &str) -> Result<Vec<u8>> {
        entry(service, id)?.get_secret().map_err(|e| match e {
            keyring::Error::NoEntry => Error::Missing,
            _ => Error::Access,
        })
    }
    #[cfg(all(test, windows))]
    pub fn set_generic_password(service: &str, id: &str, bytes: &[u8]) -> Result<()> {
        entry(service, id)?
            .set_secret(bytes)
            .map_err(|_| Error::Access)
    }
    #[cfg(all(test, windows))]
    pub fn delete_generic_password(service: &str, id: &str) -> Result<()> {
        entry(service, id)?
            .delete_credential()
            .map_err(|_| Error::Access)
    }
}

pub use native::*;

#[cfg(all(windows, test))]
#[test]
fn windows_binary_credential_roundtrip() {
    let id = uuid::Uuid::new_v4().to_string();
    let service = "dev.datahub.ci";
    let data = [0, 0xff, 0x80, 1, 0];
    set_generic_password(service, &id, &data).unwrap();
    let read = get_generic_password(service, &id);
    delete_generic_password(service, &id).unwrap();
    assert_eq!(read.unwrap(), data);
    assert_eq!(get_generic_password(service, &id), Err(Error::Missing));
}
