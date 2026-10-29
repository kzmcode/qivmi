//! Gmail REST client: auth header injection, batch requests, token-bucket rate limiting, retries.
pub mod batch;
pub mod ratelimit;
pub mod types;

use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use rand::Rng;
use reqwest::{Method, RequestBuilder};
use serde::de::DeserializeOwned;

use crate::auth::AuthManager;
use crate::error::{Error, Result};
use ratelimit::RateLimiter;
use types::*;

pub const API_BASE: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
const UPLOAD_SEND_URL: &str = "https://gmail.googleapis.com/upload/gmail/v1/users/me/messages/send";
/// Max sub-requests per batch call.
pub const BATCH_LIMIT: usize = 50;
const MAX_ATTEMPTS: u32 = 5;
/// RFC 822 messages larger than this go through the upload endpoint.
const UPLOAD_THRESHOLD: usize = 4 * 1024 * 1024;

const METADATA_HEADERS: &[&str] =
    &["From", "To", "Cc", "Subject", "Date", "Message-ID", "References", "In-Reply-To", "Content-Type"];

/// Per-account Gmail client. Cheap to clone.
#[derive(Clone)]
pub struct GmailClient {
    pub account_id: String,
    http: reqwest::Client,
    auth: Arc<AuthManager>,
    limiter: Arc<RateLimiter>,
}

fn format_str(f: MessageFormat) -> &'static str {
    match f {
        MessageFormat::Metadata => "metadata",
        MessageFormat::Full => "full",
        MessageFormat::Minimal => "minimal",
    }
}

/// Query pairs for messages.get.
fn get_query(format: MessageFormat) -> Vec<(&'static str, &'static str)> {
    let mut q = vec![("format", format_str(format))];
    if format == MessageFormat::Metadata {
        q.extend(METADATA_HEADERS.iter().map(|h| ("metadataHeaders", *h)));
    }
    q
}

/// Extract (message, reasons) from Google's error JSON.
fn parse_error_body(body: &str) -> (String, Vec<String>) {
    let v: serde_json::Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return (body.chars().take(300).collect(), vec![]),
    };
    let e = &v["error"];
    let msg = e["message"].as_str().map(|s| s.to_string()).unwrap_or_else(|| body.chars().take(300).collect());
    let mut reasons: Vec<String> = e["errors"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x["reason"].as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    if let Some(d) = e["details"].as_array() {
        reasons.extend(d.iter().filter_map(|x| x["reason"].as_str().map(|s| s.to_string())));
    }
    (msg, reasons)
}

/// Per-user/per-minute quota errors. Google reports these as 429 or as 403 with
/// `rateLimitExceeded`, `RATE_LIMIT_EXCEEDED` or only a "Quota exceeded ... per minute" message.
fn is_rate_limited(status: u16, message: &str, reasons: &[String]) -> bool {
    status == 429
        || (status == 403
            && (reasons.iter().any(|r| {
                let r = r.to_ascii_lowercase();
                r == "userratelimitexceeded" || r == "ratelimitexceeded" || r == "rate_limit_exceeded"
            }) || (message.contains("Quota exceeded") && message.contains("per minute"))))
}

fn is_retryable(status: u16, message: &str, reasons: &[String]) -> bool {
    (500..600).contains(&status) || is_rate_limited(status, message, reasons)
}

/// After a quota error, wait out Google's per-minute window before any further request.
const RATE_LIMIT_PAUSE: Duration = Duration::from_secs(60);

async fn backoff(attempt: u32) {
    let base = 500u64 * (1u64 << attempt.min(6));
    let jitter = rand::thread_rng().gen_range(0..=base / 2);
    tokio::time::sleep(Duration::from_millis((base + jitter).min(32_000))).await;
}

fn decode_b64url(s: &str) -> Result<Vec<u8>> {
    let t = s.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(t)
        .or_else(|_| URL_SAFE.decode(s.trim()))
        .or_else(|_| {
            // Tolerate standard-alphabet input.
            let conv: String = t.chars().map(|c| match c { '+' => '-', '/' => '_', c => c }).collect();
            URL_SAFE_NO_PAD.decode(conv)
        })
        .map_err(|e| Error::Other(format!("base64 のデコードに失敗しました: {e}")))
}

impl GmailClient {
    /// `limiter` should be shared per account (5,000 units/min self-limit).
    pub fn new(account_id: String, http: reqwest::Client, auth: Arc<AuthManager>, limiter: Arc<RateLimiter>) -> Self {
        GmailClient { account_id, http, auth, limiter }
    }

    /// Core request loop: quota, bearer token, 401 refresh, retry/backoff. Returns the success body.
    /// `make` builds the request (without auth header) from the shared http client.
    async fn execute(&self, units: u32, make: impl Fn(&reqwest::Client) -> RequestBuilder) -> Result<(reqwest::header::HeaderMap, Vec<u8>)> {
        let mut attempt = 0u32;
        let mut reauthed = false;
        loop {
            self.limiter.acquire(units).await;
            let token = self.auth.access_token(&self.account_id).await?;
            let sent = make(&self.http).bearer_auth(token).send().await;
            let resp = match sent {
                Ok(r) => r,
                Err(e) if (e.is_timeout() || e.is_connect()) && attempt + 1 < MAX_ATTEMPTS => {
                    backoff(attempt).await;
                    attempt += 1;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let status = resp.status().as_u16();
            let headers = resp.headers().clone();
            let bytes = resp.bytes().await?.to_vec();
            if (200..300).contains(&status) {
                return Ok((headers, bytes));
            }
            if status == 401 && !reauthed {
                reauthed = true;
                self.auth.invalidate(&self.account_id).await;
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            let (message, reasons) = parse_error_body(&text);
            if is_retryable(status, &message, &reasons) {
                if is_rate_limited(status, &message, &reasons) {
                    log::warn!("gmail quota exceeded for {}; pausing requests for {}s", self.account_id, RATE_LIMIT_PAUSE.as_secs());
                    self.limiter.pause(RATE_LIMIT_PAUSE).await;
                }
                if attempt + 1 < MAX_ATTEMPTS {
                    backoff(attempt).await;
                    attempt += 1;
                    continue;
                }
                if status == 429 || status == 403 {
                    return Err(Error::RateLimited);
                }
            }
            if status == 401 {
                return Err(Error::NeedsReauth(self.account_id.clone()));
            }
            return Err(Error::Api { status, message });
        }
    }

    async fn json<T: DeserializeOwned>(&self, units: u32, make: impl Fn(&reqwest::Client) -> RequestBuilder) -> Result<T> {
        let (_, bytes) = self.execute(units, make).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// users.getProfile (1 unit)
    pub async fn get_profile(&self) -> Result<Profile> {
        self.json(1, |h| h.get(format!("{API_BASE}/profile"))).await
    }

    /// messages.list (5 units). `q` e.g. "newer_than:1y". `max_results` <= 500.
    pub async fn list_messages(&self, q: &str, page_token: Option<&str>, max_results: u32) -> Result<ListMessagesResponse> {
        let mut query: Vec<(&str, String)> = vec![("maxResults", max_results.min(500).to_string())];
        if !q.is_empty() {
            query.push(("q", q.to_string()));
        }
        if let Some(t) = page_token {
            query.push(("pageToken", t.to_string()));
        }
        self.json(5, |h| h.get(format!("{API_BASE}/messages")).query(&query)).await
    }

    /// messages.get (5 units).
    pub async fn get_message(&self, id: &str, format: MessageFormat) -> Result<GmailMessage> {
        let query = get_query(format);
        self.json(5, |h| h.get(format!("{API_BASE}/messages/{id}")).query(&query)).await
    }

    /// messages.get for many ids via batch endpoint (chunks of BATCH_LIMIT, 5 units each).
    /// Returns messages in arbitrary order; ids that 404 are skipped. Failed sub-requests due to
    /// 429/5xx are retried with exponential backoff.
    pub async fn get_messages_batch(&self, ids: &[String], format: MessageFormat) -> Result<Vec<GmailMessage>> {
        // Build in a block so the (non-Send) serializer is dropped before any await.
        let qs = {
            let mut ser = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in get_query(format) {
                ser.append_pair(k, v);
            }
            ser.finish()
        };
        let parts = self.batch_call("GET", ids, |id| format!("/gmail/v1/users/me/messages/{id}?{qs}")).await?;
        parts
            .into_iter()
            .filter(|p| (200..300).contains(&p.status))
            .map(|p| Ok(serde_json::from_str::<GmailMessage>(&p.body)?))
            .collect()
    }

    /// messages.trash for many ids via the batch endpoint (5 units each). Unlike adding the TRASH
    /// label with batchModify, this also removes INBOX like Gmail's own "Delete". Missing ids are
    /// ignored.
    pub async fn trash_messages(&self, ids: &[String]) -> Result<()> {
        self.batch_call("POST", ids, |id| format!("/gmail/v1/users/me/messages/{id}/trash")).await?;
        Ok(())
    }

    /// Run one sub-request per id through the batch endpoint (chunks of BATCH_LIMIT, 5 units each).
    /// Returns the final 2xx/404 parts; retryable failures (quota, 5xx, missing parts) are retried
    /// with backoff, other errors abort.
    async fn batch_call(&self, method: &str, ids: &[String], path: impl Fn(&str) -> String) -> Result<Vec<batch::BatchPart>> {
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(BATCH_LIMIT) {
            let mut pending: Vec<&String> = chunk.iter().collect();
            let mut attempt = 0u32;
            while !pending.is_empty() {
                let paths: Vec<String> = pending.iter().map(|id| path(id)).collect();
                let (boundary, body) = batch::build_batch_body_with_method(method, &paths);
                let ct = format!("multipart/mixed; boundary={boundary}");
                let (headers, bytes) = self
                    .execute(5 * pending.len() as u32, |h| {
                        h.post(batch::BATCH_URL).header(reqwest::header::CONTENT_TYPE, ct.clone()).body(body.clone())
                    })
                    .await?;
                let resp_ct = headers
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                let parts = batch::parse_batch_response(&resp_ct, &String::from_utf8_lossy(&bytes))?;
                let mut retry: Vec<&String> = Vec::new();
                let mut last_err: Option<Error> = None;
                let mut rate_limited = false;
                let mut seen = vec![false; pending.len()];
                for p in parts {
                    let Some(&id) = pending.get(p.index) else { continue };
                    seen[p.index] = true;
                    if (200..300).contains(&p.status) || p.status == 404 {
                        out.push(p);
                    } else {
                        let (message, reasons) = parse_error_body(&p.body);
                        if is_retryable(p.status, &message, &reasons) {
                            rate_limited |= is_rate_limited(p.status, &message, &reasons);
                            retry.push(id);
                            last_err = Some(Error::Api { status: p.status, message });
                        } else {
                            return Err(Error::Api { status: p.status, message });
                        }
                    }
                }
                // Sub-requests missing from the response are retried too.
                for (i, s) in seen.iter().enumerate() {
                    if !s {
                        retry.push(pending[i]);
                    }
                }
                if retry.is_empty() {
                    break;
                }
                attempt += 1;
                if attempt >= MAX_ATTEMPTS {
                    return Err(last_err.unwrap_or(Error::RateLimited));
                }
                if rate_limited {
                    log::warn!("gmail quota exceeded in batch for {}; pausing requests for {}s", self.account_id, RATE_LIMIT_PAUSE.as_secs());
                    self.limiter.pause(RATE_LIMIT_PAUSE).await;
                }
                backoff(attempt).await;
                pending = retry;
            }
        }
        Ok(out)
    }

    /// history.list (2 units). types: messageAdded, messageDeleted, labelAdded, labelRemoved.
    /// 404 => Error::HistoryExpired.
    pub async fn list_history(&self, start_history_id: &str, page_token: Option<&str>) -> Result<HistoryResponse> {
        let mut query: Vec<(&str, String)> = vec![
            ("startHistoryId", start_history_id.to_string()),
            ("maxResults", "500".into()),
            ("historyTypes", "messageAdded".into()),
            ("historyTypes", "messageDeleted".into()),
            ("historyTypes", "labelAdded".into()),
            ("historyTypes", "labelRemoved".into()),
        ];
        if let Some(t) = page_token {
            query.push(("pageToken", t.to_string()));
        }
        match self.json(2, |h| h.get(format!("{API_BASE}/history")).query(&query)).await {
            Err(Error::Api { status: 404, .. }) => Err(Error::HistoryExpired),
            r => r,
        }
    }

    /// messages.batchModify (50 units). Up to 1000 ids.
    pub async fn batch_modify(&self, ids: &[String], add_labels: &[&str], remove_labels: &[&str]) -> Result<()> {
        for chunk in ids.chunks(1000) {
            let body = serde_json::json!({ "ids": chunk, "addLabelIds": add_labels, "removeLabelIds": remove_labels });
            self.execute(50, |h| h.post(format!("{API_BASE}/messages/batchModify")).json(&body)).await?;
        }
        Ok(())
    }

    /// messages.send (100 units) with an RFC 822 message.
    pub async fn send_raw(&self, rfc822: &[u8], thread_id: Option<&str>) -> Result<SentMessage> {
        if rfc822.len() <= UPLOAD_THRESHOLD {
            let mut body = serde_json::json!({ "raw": URL_SAFE_NO_PAD.encode(rfc822) });
            if let Some(t) = thread_id {
                body["threadId"] = t.into();
            }
            return self.json(100, |h| h.post(format!("{API_BASE}/messages/send")).json(&body)).await;
        }
        match thread_id {
            None => {
                self.json(100, |h| {
                    h.post(UPLOAD_SEND_URL)
                        .query(&[("uploadType", "media")])
                        .header(reqwest::header::CONTENT_TYPE, "message/rfc822")
                        .body(rfc822.to_vec())
                })
                .await
            }
            Some(t) => {
                // multipart/related: JSON metadata (threadId) + message/rfc822 media.
                let boundary = format!("qivmisend{}", crate::auth::oauth::random_urlsafe(12).replace(['-', '_'], "x"));
                let meta = serde_json::json!({ "threadId": t }).to_string();
                let mut body = Vec::with_capacity(rfc822.len() + 512);
                body.extend_from_slice(
                    format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: message/rfc822\r\n\r\n").as_bytes(),
                );
                body.extend_from_slice(rfc822);
                body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
                self.json(100, |h| {
                    h.post(UPLOAD_SEND_URL)
                        .query(&[("uploadType", "multipart")])
                        .header(reqwest::header::CONTENT_TYPE, format!("multipart/related; boundary={boundary}"))
                        .body(body.clone())
                })
                .await
            }
        }
    }

    /// messages.attachments.get (5 units). Returns decoded bytes.
    pub async fn get_attachment(&self, message_id: &str, attachment_id: &str) -> Result<Vec<u8>> {
        #[derive(serde::Deserialize)]
        struct Att {
            #[serde(default)]
            data: String,
        }
        let a: Att = self
            .json(5, |h| h.get(format!("{API_BASE}/messages/{message_id}/attachments/{attachment_id}")))
            .await?;
        decode_b64url(&a.data)
    }

    /// users.watch (100 units) — optional Pub/Sub.
    pub async fn watch(&self, topic: &str) -> Result<WatchResponse> {
        let body = serde_json::json!({ "topicName": topic, "labelIds": ["INBOX"], "labelFilterBehavior": "INCLUDE" });
        self.json(100, |h| h.post(format!("{API_BASE}/watch")).json(&body)).await
    }

    /// Access token for other Google APIs (e.g. Pub/Sub pull) using the same account.
    pub async fn access_token(&self) -> Result<String> {
        self.auth.access_token(&self.account_id).await
    }
}

#[allow(dead_code)]
fn _assert_method(_: Method) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_with_and_without_padding() {
        assert_eq!(decode_b64url("aGVsbG8").unwrap(), b"hello");
        assert_eq!(decode_b64url("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_b64url("-_8").unwrap(), vec![0xfb, 0xff]);
        assert_eq!(decode_b64url("+/8=").unwrap(), vec![0xfb, 0xff]);
    }

    #[test]
    fn error_body_parsing() {
        let (m, r) = parse_error_body(
            r#"{"error":{"code":403,"message":"Rate Limit Exceeded","errors":[{"reason":"userRateLimitExceeded"}]}}"#,
        );
        assert_eq!(m, "Rate Limit Exceeded");
        assert!(is_retryable(403, "", &r));
        assert!(!is_retryable(403, "", &["forbidden".to_string()]));
        assert!(is_retryable(503, "", &[]));
        assert!(!is_retryable(400, "", &[]));
        // The error seen in practice: no `errors[].reason`, only the message.
        let quota = "Quota exceeded for quota metric 'Total Query Cost' and limit 'Units per minute per user' of service 'gmail.googleapis.com' for consumer 'project_number:1'.";
        assert!(is_rate_limited(403, quota, &[]));
        assert!(is_rate_limited(403, "", &["RATE_LIMIT_EXCEEDED".to_string()]));
        assert!(!is_rate_limited(403, "Daily Limit Exceeded", &[]));
    }

    #[test]
    fn metadata_query_has_headers() {
        let q = get_query(MessageFormat::Metadata);
        assert_eq!(q.iter().filter(|(k, _)| *k == "metadataHeaders").count(), METADATA_HEADERS.len());
        assert_eq!(get_query(MessageFormat::Full).len(), 1);
    }
}
