//! Sync engine: initial sync (metadata first, bodies lazily), history.list polling, body fetch
//! queue, older-mail fetch, read sync, offline detection. Emits events from `crate::events`.
use std::sync::Arc;

use tauri::AppHandle;

use crate::auth::AuthManager;
use crate::db::Db;
use crate::error::Result;
use crate::gmail::GmailClient;
use crate::models::SyncStatus;

pub const POLL_ACTIVE_SECS: u64 = 20;
pub const POLL_BACKGROUND_SECS: u64 = 60;
pub const POLL_WITH_PUBSUB_SECS: u64 = 300;

pub struct SyncManager {
    // implementation detail
}

impl SyncManager {
    pub fn new(app: AppHandle, db: Arc<Db>, auth: Arc<AuthManager>, http: reqwest::Client) -> Arc<Self> {
        let _ = (app, db, auth, http);
        todo!()
    }

    /// Spawn background tasks for all accounts in the DB (initial sync if not done, polling,
    /// body worker, Pub/Sub if enabled, outbox retry hook). Call once at app start.
    pub fn start(self: &Arc<Self>) {
        todo!()
    }

    /// A new account was logged in: run initial sync and start polling it.
    pub fn add_account(self: &Arc<Self>, account_id: &str) {
        let _ = account_id;
        todo!()
    }

    /// Stop tasks for an account (DB rows are deleted by the caller).
    pub fn remove_account(&self, account_id: &str) {
        let _ = account_id;
        todo!()
    }

    /// Gmail client for an account (shared per-account rate limiter).
    pub fn client(&self, account_id: &str) -> GmailClient {
        let _ = account_id;
        todo!()
    }

    /// Window focus changed → polling interval 20 s (focused) / 60 s (background).
    pub fn set_window_focused(&self, focused: bool) {
        let _ = focused;
        todo!()
    }

    /// Poll all accounts immediately (wake from sleep / network back / manual).
    pub fn trigger_now(&self) {
        todo!()
    }

    /// Fetch bodies of this conversation's messages with top priority.
    pub fn prioritize_conversation(&self, conversation_id: i64) {
        let _ = conversation_id;
        todo!()
    }

    /// Fetch mail older than what we have for this peer (`from:x OR to:x before:<oldest>`), one
    /// page (max 100). Returns number of newly stored messages (0 = reached the end).
    pub async fn fetch_older(&self, conversation_id: i64) -> Result<u32> {
        let _ = conversation_id;
        todo!()
    }

    /// Mark local messages read and call messages.batchModify(remove UNREAD) once.
    /// When offline the remote update is retried on the next successful poll.
    pub async fn mark_read(&self, message_ids: &[i64]) -> Result<()> {
        let _ = message_ids;
        todo!()
    }

    pub fn statuses(&self) -> Vec<SyncStatus> {
        todo!()
    }

    /// Whether the last API call succeeded (used for offline send queueing).
    pub fn is_online(&self) -> bool {
        todo!()
    }

    /// Recompute and set the Dock badge.
    pub fn refresh_badge(&self) {
        todo!()
    }
}
