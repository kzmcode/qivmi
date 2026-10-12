//! Thin wrapper over the `keyring` crate.
use super::ClientCredentials;
use crate::error::Result;

pub fn load_client() -> Result<Option<ClientCredentials>> { todo!() }
pub fn save_client(creds: &ClientCredentials) -> Result<()> { let _ = creds; todo!() }
pub fn delete_client() -> Result<()> { todo!() }
pub fn load_refresh_token(account_id: &str) -> Result<Option<String>> { let _ = account_id; todo!() }
pub fn save_refresh_token(account_id: &str, token: &str) -> Result<()> { let _ = (account_id, token); todo!() }
pub fn delete_refresh_token(account_id: &str) -> Result<()> { let _ = account_id; todo!() }
