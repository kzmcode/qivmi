//! OAuth 2.0 for installed apps (loopback redirect + PKCE) and macOS keychain storage.
//!
//! Keychain layout (service = KEYCHAIN_SERVICE):
//! - account "oauth-client"          → JSON `ClientCredentials`
//! - account "refresh:<account_id>"  → refresh token string
pub mod keychain;
pub mod oauth;

use std::collections::HashMap;

use tokio::sync::Mutex;

use crate::error::Result;
use crate::models::ClientInfo;

pub const KEYCHAIN_SERVICE: &str = "app.quiv.desktop";
pub const SCOPES: &[&str] = &["https://www.googleapis.com/auth/gmail.modify", "openid", "email"];
pub const SCOPE_PUBSUB: &str = "https://www.googleapis.com/auth/pubsub";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClientCredentials {
    pub client_id: String,
    pub client_secret: String,
    pub project_id: Option<String>,
}

/// Result of a successful interactive login.
#[derive(Debug, Clone)]
pub struct LoginResult {
    /// Google `sub` (stable account id).
    pub account_id: String,
    pub email: String,
    pub display_name: Option<String>,
}

/// Parse a `client_secret_*.json` downloaded from Cloud Console ("installed" app type).
/// Rejects "web" clients with a helpful message.
pub fn parse_client_secret_json(json: &str) -> Result<ClientCredentials> {
    let _ = json;
    todo!()
}

struct CachedToken {
    access_token: String,
    expires_at_ms: i64,
}

/// Shared auth state. Holds cached access tokens per account.
pub struct AuthManager {
    http: reqwest::Client,
    tokens: Mutex<HashMap<String, CachedToken>>,
}

impl AuthManager {
    pub fn new(http: reqwest::Client) -> Self {
        AuthManager { http, tokens: Mutex::new(HashMap::new()) }
    }

    pub fn client_info(&self) -> Result<Option<ClientInfo>> {
        Ok(keychain::load_client()?.map(|c| ClientInfo { client_id: c.client_id, project_id: c.project_id }))
    }

    /// Validate + store client credentials JSON content in the keychain.
    pub fn import_client(&self, json: &str) -> Result<ClientInfo> {
        let creds = parse_client_secret_json(json)?;
        keychain::save_client(&creds)?;
        Ok(ClientInfo { client_id: creds.client_id, project_id: creds.project_id })
    }

    pub fn remove_client(&self) -> Result<()> {
        keychain::delete_client()
    }

    /// Run the interactive loopback + PKCE flow: bind 127.0.0.1:0, open the browser via
    /// `open_url`, wait (max 5 min) for the redirect, exchange the code, fetch the email/sub from
    /// the id_token or userinfo endpoint, store the refresh token in the keychain.
    /// `extra_scopes` e.g. [SCOPE_PUBSUB] when Pub/Sub is enabled.
    pub async fn login(&self, extra_scopes: &[&str], open_url: impl Fn(&str) + Send) -> Result<LoginResult> {
        let _ = (&self.http, extra_scopes, open_url);
        let _ = &self.tokens;
        todo!()
    }

    /// Valid access token for an account (refreshing when < 60 s left).
    /// `invalid_grant` → Error::NeedsReauth(account_id).
    pub async fn access_token(&self, account_id: &str) -> Result<String> {
        let _ = account_id;
        let _: Option<CachedToken> = None;
        todo!()
    }

    /// Forget cached token and delete refresh token from keychain.
    pub async fn logout(&self, account_id: &str) -> Result<()> {
        let _ = account_id;
        todo!()
    }
}
