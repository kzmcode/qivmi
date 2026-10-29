//! OAuth 2.0 for installed apps (loopback redirect + PKCE) and macOS keychain storage.
//!
//! Keychain layout (service = KEYCHAIN_SERVICE):
//! - account "oauth-client"          → JSON `ClientCredentials`
//! - account "refresh:<account_id>"  → refresh token string
pub mod keychain;
pub mod oauth;

use std::collections::HashMap;
use std::time::Duration;

use tokio::sync::Mutex;

use crate::error::{Error, Result};
use crate::models::ClientInfo;

pub const KEYCHAIN_SERVICE: &str = "app.qivmi.desktop";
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
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| {
        Error::Invalid("JSON を読み取れませんでした。Cloud Console からダウンロードした client_secret_*.json をそのまま選択してください。".into())
    })?;
    let inst = match v.get("installed") {
        Some(i) => i,
        None if v.get("web").is_some() => {
            return Err(Error::Invalid(
                "このクライアントは「ウェブアプリケーション」用です。OAuth クライアント ID の種類は「デスクトップアプリ」で作成し直してください。".into(),
            ))
        }
        None => {
            return Err(Error::Invalid(
                "\"installed\" キーが見つかりません。「デスクトップアプリ」タイプの OAuth クライアントの JSON を指定してください。".into(),
            ))
        }
    };
    let field = |k: &str| inst.get(k).and_then(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let client_id = field("client_id").ok_or_else(|| Error::Invalid("client_id が見つかりません。".into()))?;
    let client_secret = field("client_secret").ok_or_else(|| Error::Invalid("client_secret が見つかりません。".into()))?;
    if !client_id.ends_with(".apps.googleusercontent.com") {
        return Err(Error::Invalid("client_id の形式が正しくありません(…apps.googleusercontent.com で終わる必要があります)。".into()));
    }
    Ok(ClientCredentials { client_id, client_secret, project_id: field("project_id") })
}

struct CachedToken {
    access_token: String,
    expires_at_ms: i64,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(serde::Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<i64>,
    refresh_token: Option<String>,
}

#[derive(serde::Deserialize)]
struct UserInfo {
    sub: String,
    email: Option<String>,
    name: Option<String>,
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
    /// the userinfo endpoint, store the refresh token in the keychain.
    /// `extra_scopes` e.g. [SCOPE_PUBSUB] when Pub/Sub is enabled.
    pub async fn login(&self, extra_scopes: &[&str], open_url: impl Fn(&str) + Send) -> Result<LoginResult> {
        let creds = keychain::load_client()?.ok_or(Error::NoClientCredentials)?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let redirect_uri = format!("http://127.0.0.1:{port}");
        let (verifier, challenge) = oauth::pkce_pair();
        let state = oauth::random_urlsafe(24);
        let scopes: Vec<&str> = SCOPES.iter().copied().chain(extra_scopes.iter().copied()).collect();
        let url = oauth::build_auth_url(&creds.client_id, &redirect_uri, &scopes, &state, &challenge);
        open_url(&url);

        let code = tokio::time::timeout(Duration::from_secs(300), oauth::wait_for_code(&listener, &state))
            .await
            .map_err(|_| Error::Other("ログインがタイムアウトしました(5分)。もう一度お試しください。".into()))??;
        drop(listener);

        let resp = self
            .http
            .post(oauth::TOKEN_URL)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("client_id", creds.client_id.as_str()),
                ("client_secret", creds.client_secret.as_str()),
                ("redirect_uri", redirect_uri.as_str()),
                ("code_verifier", verifier.as_str()),
            ])
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(Error::Other(format!("トークンの取得に失敗しました: {}", token_error_message(&text))));
        }
        let tok: TokenResponse = serde_json::from_str(&text)?;
        let refresh = tok.refresh_token.clone().ok_or_else(|| {
            Error::Other("refresh token が取得できませんでした。アプリのアクセス権を一度削除して再度お試しください。".into())
        })?;

        let ui = self.http.get(oauth::USERINFO_URL).bearer_auth(&tok.access_token).send().await?;
        if !ui.status().is_success() {
            return Err(Error::Other(format!("ユーザー情報の取得に失敗しました (HTTP {})", ui.status().as_u16())));
        }
        let info: UserInfo = ui.json().await?;
        let email = info.email.ok_or_else(|| Error::Other("メールアドレスを取得できませんでした。".into()))?;

        keychain::save_refresh_token(&info.sub, &refresh)?;
        self.tokens.lock().await.insert(
            info.sub.clone(),
            CachedToken { access_token: tok.access_token, expires_at_ms: now_ms() + tok.expires_in.unwrap_or(3600) * 1000 },
        );
        Ok(LoginResult { account_id: info.sub, email, display_name: info.name })
    }

    /// Valid access token for an account (refreshing when < 60 s left).
    /// `invalid_grant` → Error::NeedsReauth(account_id).
    pub async fn access_token(&self, account_id: &str) -> Result<String> {
        // The map lock is held across the refresh so concurrent callers don't refresh twice.
        let mut tokens = self.tokens.lock().await;
        if let Some(c) = tokens.get(account_id) {
            if c.expires_at_ms - now_ms() > 60_000 {
                return Ok(c.access_token.clone());
            }
        }
        let creds = keychain::load_client()?.ok_or(Error::NoClientCredentials)?;
        let refresh =
            keychain::load_refresh_token(account_id)?.ok_or_else(|| Error::NeedsReauth(account_id.to_string()))?;
        let resp = self
            .http
            .post(oauth::TOKEN_URL)
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh.as_str()),
                ("client_id", creds.client_id.as_str()),
                ("client_secret", creds.client_secret.as_str()),
            ])
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            if is_invalid_grant(status.as_u16(), &text) {
                tokens.remove(account_id);
                return Err(Error::NeedsReauth(account_id.to_string()));
            }
            return Err(Error::Api { status: status.as_u16(), message: token_error_message(&text) });
        }
        let tok: TokenResponse = serde_json::from_str(&text)?;
        if let Some(new_refresh) = &tok.refresh_token {
            if *new_refresh != refresh {
                let _ = keychain::save_refresh_token(account_id, new_refresh);
            }
        }
        let access = tok.access_token.clone();
        tokens.insert(
            account_id.to_string(),
            CachedToken { access_token: tok.access_token, expires_at_ms: now_ms() + tok.expires_in.unwrap_or(3600) * 1000 },
        );
        Ok(access)
    }

    /// Drop the cached access token (e.g. after a 401) so the next call refreshes.
    pub(crate) async fn invalidate(&self, account_id: &str) {
        self.tokens.lock().await.remove(account_id);
    }

    /// Forget cached token and delete refresh token from keychain.
    pub async fn logout(&self, account_id: &str) -> Result<()> {
        self.tokens.lock().await.remove(account_id);
        if let Ok(Some(rt)) = keychain::load_refresh_token(account_id) {
            let _ = tokio::time::timeout(
                Duration::from_secs(10),
                self.http.post(oauth::REVOKE_URL).form(&[("token", rt.as_str())]).send(),
            )
            .await;
        }
        keychain::delete_refresh_token(account_id)
    }
}

fn is_invalid_grant(status: u16, body: &str) -> bool {
    status == 400
        && serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(|e| e == "invalid_grant"))
            .unwrap_or(false)
}

fn token_error_message(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .map(|v| {
            let e = v.get("error").and_then(|x| x.as_str()).unwrap_or("");
            let d = v.get("error_description").and_then(|x| x.as_str()).unwrap_or("");
            format!("{e} {d}").trim().to_string()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| body.chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"installed":{"client_id":"123-abc.apps.googleusercontent.com","project_id":"p1","auth_uri":"https://accounts.google.com/o/oauth2/auth","client_secret":"GOCSPX-x","redirect_uris":["http://localhost"]}}"#;

    #[test]
    fn parses_installed() {
        let c = parse_client_secret_json(GOOD).unwrap();
        assert_eq!(c.client_id, "123-abc.apps.googleusercontent.com");
        assert_eq!(c.client_secret, "GOCSPX-x");
        assert_eq!(c.project_id.as_deref(), Some("p1"));
    }

    #[test]
    fn rejects_web_and_bad() {
        let e = parse_client_secret_json(r#"{"web":{"client_id":"a.apps.googleusercontent.com","client_secret":"s"}}"#).unwrap_err();
        assert!(e.to_string().contains("デスクトップアプリ"));
        assert!(parse_client_secret_json("nope").is_err());
        assert!(parse_client_secret_json(r#"{"installed":{"client_id":"x","client_secret":"s"}}"#).is_err());
        assert!(parse_client_secret_json(r#"{"installed":{"client_id":"a.apps.googleusercontent.com"}}"#).is_err());
    }

    #[test]
    fn invalid_grant_detection() {
        assert!(is_invalid_grant(400, r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#));
        assert!(!is_invalid_grant(400, r#"{"error":"invalid_client"}"#));
        assert!(!is_invalid_grant(500, r#"{"error":"invalid_grant"}"#));
    }
}
