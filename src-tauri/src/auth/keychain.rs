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

fn delete(account: &str) -> Result<()> {
    match keyring::Entry::new(KEYCHAIN_SERVICE, account)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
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
