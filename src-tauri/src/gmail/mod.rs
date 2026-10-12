//! Gmail REST client: auth header injection, batch requests, token-bucket rate limiting, retries.
pub mod types;
pub mod ratelimit;

use std::sync::Arc;

use crate::auth::AuthManager;
use crate::error::Result;
use ratelimit::RateLimiter;
use types::*;

pub const API_BASE: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
/// Max sub-requests per batch call.
pub const BATCH_LIMIT: usize = 50;

/// Per-account Gmail client. Cheap to clone.
#[derive(Clone)]
pub struct GmailClient {
    pub account_id: String,
    http: reqwest::Client,
    auth: Arc<AuthManager>,
    limiter: Arc<RateLimiter>,
}

impl GmailClient {
    /// `limiter` should be shared per account (5,000 units/min self-limit).
    pub fn new(account_id: String, http: reqwest::Client, auth: Arc<AuthManager>, limiter: Arc<RateLimiter>) -> Self {
        GmailClient { account_id, http, auth, limiter }
    }

    /// users.getProfile (1 unit)
    pub async fn get_profile(&self) -> Result<Profile> {
        let _ = (&self.http, &self.auth, &self.limiter);
        todo!()
    }

    /// messages.list (5 units). `q` e.g. "newer_than:1y". `max_results` <= 500.
    pub async fn list_messages(&self, q: &str, page_token: Option<&str>, max_results: u32) -> Result<ListMessagesResponse> {
        let _ = (q, page_token, max_results);
        todo!()
    }

    /// messages.get (5 units).
    pub async fn get_message(&self, id: &str, format: MessageFormat) -> Result<GmailMessage> {
        let _ = (id, format);
        todo!()
    }

    /// messages.get for many ids via batch endpoint (chunks of BATCH_LIMIT, 5 units each).
    /// Returns messages in arbitrary order; ids that 404 are skipped. Failed sub-requests due to
    /// 429 are retried with exponential backoff.
    pub async fn get_messages_batch(&self, ids: &[String], format: MessageFormat) -> Result<Vec<GmailMessage>> {
        let _ = (ids, format);
        todo!()
    }

    /// history.list (2 units). types: messageAdded, messageDeleted, labelAdded, labelRemoved.
    /// 404 => Error::HistoryExpired.
    pub async fn list_history(&self, start_history_id: &str, page_token: Option<&str>) -> Result<HistoryResponse> {
        let _ = (start_history_id, page_token);
        todo!()
    }

    /// messages.batchModify (50 units). Up to 1000 ids.
    pub async fn batch_modify(&self, ids: &[String], add_labels: &[&str], remove_labels: &[&str]) -> Result<()> {
        let _ = (ids, add_labels, remove_labels);
        todo!()
    }

    /// messages.send (100 units) with an RFC 822 message.
    pub async fn send_raw(&self, rfc822: &[u8], thread_id: Option<&str>) -> Result<SentMessage> {
        let _ = (rfc822, thread_id);
        todo!()
    }

    /// messages.attachments.get (5 units). Returns decoded bytes.
    pub async fn get_attachment(&self, message_id: &str, attachment_id: &str) -> Result<Vec<u8>> {
        let _ = (message_id, attachment_id);
        todo!()
    }

    /// users.watch (100 units) — optional Pub/Sub.
    pub async fn watch(&self, topic: &str) -> Result<WatchResponse> {
        let _ = topic;
        todo!()
    }

    /// Access token for other Google APIs (e.g. Pub/Sub pull) using the same account.
    pub async fn access_token(&self) -> Result<String> {
        self.auth.access_token(&self.account_id).await
    }
}
