//! Outgoing mail: 5-second undo window, build MIME, send, offline outbox retry.
use std::sync::Arc;

use tauri::AppHandle;

use crate::db::Db;
use crate::error::Result;
use crate::models::{SendRequest, SendTicket};
use crate::sync::SyncManager;

pub const UNDO_WINDOW_MS: i64 = 5_000;
/// Total attachment size limit.
pub const MAX_ATTACHMENT_BYTES: u64 = 25 * 1024 * 1024;

pub struct Sender {
    // implementation detail
}

impl Sender {
    pub fn new(app: AppHandle, db: Arc<Db>, sync: Arc<SyncManager>) -> Arc<Self> {
        let _ = (app, db, sync);
        todo!()
    }

    /// Validate (25 MB limit), schedule the send after UNDO_WINDOW_MS and return a ticket.
    /// Emits SendStatusEvent (pending → sending → sent | queued | failed). On success, the sent
    /// message is fetched and stored so it appears in the chat; the draft is deleted.
    pub fn enqueue(self: &Arc<Self>, req: SendRequest) -> Result<SendTicket> {
        let _ = req;
        todo!()
    }

    /// Cancel within the undo window. Returns false if already sending/sent.
    pub fn cancel(&self, pending_id: &str) -> bool {
        let _ = pending_id;
        todo!()
    }

    /// Retry queued outbox messages (called by the sync engine when back online).
    pub async fn flush_outbox(&self) -> Result<()> {
        todo!()
    }
}
