//! Thin wrapper over the `keyring` crate.
use super::{ClientCredentials, KEYCHAIN_SERVICE};
use crate::error::Result;

const CLIENT_ACCOUNT: &str = "oauth-client";

fn get(account: &str) -> Result<Option<String>> {
    match keyring::Entry::new(KEYCHAIN_SERVICE, account)?.get_password() {
        Ok(v) => Ok(Some(v)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn set(account: &str, value: &str) -> Result<()> {
    keyring::Entry::new(KEYCHAIN_SERVICE, account)?.set_password(value)?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn delete(account: &str) -> Result<()> {
    match keyring::Entry::new(KEYCHAIN_SERVICE, account)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(target_os = "macos")]
fn delete(account: &str) -> Result<()> {
    // keyring's legacy macOS delete ignores SecKeychainItemDelete errors.
    // SecItemDelete returns the actual OS status so callers can report a failed logout.
    delete_matching(&credential_query(KEYCHAIN_SERVICE, Some(account)))
}

fn refresh_key(account_id: &str) -> String {
    format!("refresh:{account_id}")
}

pub fn load_client() -> Result<Option<ClientCredentials>> {
    match get(CLIENT_ACCOUNT)? {
        Some(s) => Ok(Some(serde_json::from_str(&s)?)),
        None => Ok(None),
    }
}
pub fn save_client(creds: &ClientCredentials) -> Result<()> {
    set(CLIENT_ACCOUNT, &serde_json::to_string(creds)?)
}
pub fn delete_client() -> Result<()> {
    delete(CLIENT_ACCOUNT)
}
pub fn load_refresh_token(account_id: &str) -> Result<Option<String>> {
    get(&refresh_key(account_id))
}
pub fn save_refresh_token(account_id: &str, token: &str) -> Result<()> {
    set(&refresh_key(account_id), token)
}
pub fn delete_refresh_token(account_id: &str) -> Result<()> {
    delete(&refresh_key(account_id))
}

/// Delete every Qivmi credential, including tokens orphaned by a local DB reset.
#[cfg(target_os = "macos")]
pub fn delete_all() -> Result<()> {
    delete_service(KEYCHAIN_SERVICE)
}

#[cfg(target_os = "macos")]
fn delete_service(service: &str) -> Result<()> {
    delete_matching(&credential_query(service, None))
}

#[cfg(target_os = "macos")]
fn credential_query(service: &str, account: Option<&str>) -> security_framework::item::ItemSearchOptions {
    use security_framework::item::{ItemClass, ItemSearchOptions, Limit};
    let mut options = ItemSearchOptions::new();
    options.class(ItemClass::generic_password()).service(service).limit(Limit::All);
    if let Some(account) = account {
        options.account(account);
    }
    options
}

#[cfg(target_os = "macos")]
fn delete_matching(options: &security_framework::item::ItemSearchOptions) -> Result<()> {
    match options.delete() {
        Ok(()) => Ok(()),
        // errSecItemNotFound: an already empty keychain is a successful reset.
        Err(e) if e.code() == -25300 => Ok(()),
        Err(e) => Err(crate::error::Error::Keyring(e.to_string())),
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use security_framework::os::macos::keychain::CreateOptions;

    struct TemporaryKeychain(std::path::PathBuf);

    impl Drop for TemporaryKeychain {
        fn drop(&mut self) {
            let _ = std::process::Command::new("/usr/bin/security")
                .arg("delete-keychain").arg(self.0.join("test.keychain")).status();
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn deletes_orphaned_tokens_without_db_and_preserves_other_services() {
        let dir = std::env::temp_dir().join(format!("qivmi-keychain-test-{:032x}", rand::random::<u128>()));
        crate::paths::ensure_private_dir(&dir).unwrap();
        let _cleanup = TemporaryKeychain(dir.clone());
        let keychain = CreateOptions::new().password("test-only").prompt_user(false).create(dir.join("test.keychain")).unwrap();
        for account in ["oauth-client", "refresh:orphaned-1", "refresh:orphaned-2"] {
            keychain.set_generic_password(KEYCHAIN_SERVICE, account, b"synthetic-test-secret").unwrap();
        }
        keychain.set_generic_password("other.test.service", "refresh:orphaned-1", b"keep").unwrap();
        let mut one = credential_query(KEYCHAIN_SERVICE, Some("refresh:orphaned-1"));
        one.keychains(&[keychain.clone()]);
        delete_matching(&one).unwrap();
        assert_eq!(keychain.find_generic_password(KEYCHAIN_SERVICE, "refresh:orphaned-1").unwrap_err().code(), -25300);
        assert!(keychain.find_generic_password(KEYCHAIN_SERVICE, "refresh:orphaned-2").is_ok());
        let mut options = credential_query(KEYCHAIN_SERVICE, None);
        options.keychains(&[keychain.clone()]);
        delete_matching(&options).unwrap();
        delete_matching(&options).unwrap();
        for account in ["oauth-client", "refresh:orphaned-1", "refresh:orphaned-2"] {
            assert_eq!(keychain.find_generic_password(KEYCHAIN_SERVICE, account).unwrap_err().code(), -25300);
        }
        assert!(keychain.find_generic_password("other.test.service", "refresh:orphaned-1").is_ok());
        drop(keychain);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn delete_all() -> Result<()> {
    Err(crate::error::Error::Other("完全リセットは macOS のみ対応しています".into()))
}
