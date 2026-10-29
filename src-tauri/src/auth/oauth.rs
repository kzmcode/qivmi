//! Loopback redirect listener + PKCE helpers (used by `AuthManager::login`).
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::error::{Error, Result};

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
pub const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";

pub fn random_urlsafe(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// Returns (verifier, challenge) for PKCE S256.
pub fn pkce_pair() -> (String, String) {
    let verifier = random_urlsafe(48);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

pub fn build_auth_url(client_id: &str, redirect_uri: &str, scopes: &[&str], state: &str, challenge: &str) -> String {
    let mut u = url::Url::parse(AUTH_URL).expect("static url");
    u.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", &scopes.join(" "))
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    u.to_string()
}

#[derive(Debug, PartialEq, Eq)]
pub enum RedirectParams {
    Code { code: String, state: String },
    Error { error: String, state: String },
}

/// Parse the request line of a loopback redirect (`GET /?code=..&state=.. HTTP/1.1`).
/// Returns None when the request carries neither `code` nor `error` (e.g. favicon).
pub fn parse_redirect_request(request: &str) -> Option<RedirectParams> {
    let line = request.lines().next()?;
    let mut it = line.split_whitespace();
    if it.next()? != "GET" {
        return None;
    }
    let target = it.next()?;
    let u = url::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let mut code = None;
    let mut state = String::new();
    let mut err = None;
    for (k, v) in u.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = v.into_owned(),
            "error" => err = Some(v.into_owned()),
            _ => {}
        }
    }
    if let Some(error) = err {
        return Some(RedirectParams::Error { error, state });
    }
    code.map(|code| RedirectParams::Code { code, state })
}

fn html_page(ok: bool) -> String {
    let msg = if ok {
        "Qivmi: ログインが完了しました。このウィンドウを閉じてアプリに戻ってください。"
    } else {
        "Qivmi: ログインに失敗しました。このウィンドウを閉じてアプリからやり直してください。"
    };
    let body = format!(
        "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\"><title>Qivmi</title></head>\
         <body style=\"font-family:-apple-system,sans-serif;text-align:center;margin-top:20vh\"><p>{msg}</p></body></html>"
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

/// Accept connections on `listener` until one carries the OAuth redirect; reply with an HTML page.
/// Verifies `state`. Returns the authorization code.
///
/// Any local process can connect to the loopback port, so requests whose `state` doesn't match
/// are answered and ignored (they can't abort the login), and each connection gets a short read
/// timeout so an idle connection can't stall the accept loop.
pub async fn wait_for_code(listener: &TcpListener, expected_state: &str) -> Result<String> {
    loop {
        let (mut sock, _) = listener.accept().await?;
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        let read_all = async {
            while buf.len() < 16 * 1024 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                match sock.read(&mut tmp).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&tmp[..n]),
                }
            }
        };
        if tokio::time::timeout(std::time::Duration::from_secs(5), read_all).await.is_err() {
            continue;
        }
        let req = String::from_utf8_lossy(&buf).into_owned();
        match parse_redirect_request(&req) {
            None => {
                let _ = sock
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
                continue;
            }
            Some(RedirectParams::Error { state, .. }) | Some(RedirectParams::Code { state, .. })
                if state != expected_state =>
            {
                let _ = sock.write_all(html_page(false).as_bytes()).await;
                let _ = sock.shutdown().await;
                log::warn!("ignored OAuth redirect with mismatched state");
                continue;
            }
            Some(RedirectParams::Error { error: e, .. }) => {
                let _ = sock.write_all(html_page(false).as_bytes()).await;
                let _ = sock.shutdown().await;
                return Err(if e == "access_denied" {
                    Error::Cancelled
                } else {
                    Error::Other(format!("Google の認可でエラーが発生しました: {e}"))
                });
            }
            Some(RedirectParams::Code { code, .. }) => {
                let _ = sock.write_all(html_page(true).as_bytes()).await;
                let _ = sock.shutdown().await;
                return Ok(code);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc_example() {
        // RFC 7636 appendix B
        let ch = URL_SAFE_NO_PAD.encode(Sha256::digest(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert_eq!(ch, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn parses_redirects() {
        assert_eq!(
            parse_redirect_request("GET /?state=abc&code=4%2F0A HTTP/1.1\r\nHost: x\r\n\r\n"),
            Some(RedirectParams::Code { code: "4/0A".into(), state: "abc".into() })
        );
        assert_eq!(
            parse_redirect_request("GET /?error=access_denied&state=abc HTTP/1.1\r\n\r\n"),
            Some(RedirectParams::Error { error: "access_denied".into(), state: "abc".into() })
        );
        assert_eq!(parse_redirect_request("GET /favicon.ico HTTP/1.1\r\n\r\n"), None);
    }

    #[test]
    fn auth_url_has_required_params() {
        let u = build_auth_url("cid", "http://127.0.0.1:1234", &["a", "b"], "st", "ch");
        assert!(u.contains("access_type=offline") && u.contains("prompt=consent") && u.contains("scope=a+b"));
    }

    #[tokio::test]
    async fn mismatched_state_does_not_abort_login() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = tokio::spawn(async move {
            for req in [
                "GET /?error=access_denied&state=forged HTTP/1.1\r\n\r\n",
                "GET /?code=evil&state=forged HTTP/1.1\r\n\r\n",
                "GET /?code=good&state=expected HTTP/1.1\r\n\r\n",
            ] {
                let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
                s.write_all(req.as_bytes()).await.unwrap();
                let mut out = Vec::new();
                let _ = s.read_to_end(&mut out).await;
            }
        });
        let code = wait_for_code(&listener, "expected").await.unwrap();
        assert_eq!(code, "good");
        client.await.unwrap();
    }
}
