//! SQLite (rusqlite, bundled). Schema per requirements §6 + `settings` and `outbox` tables.
//! WAL, synchronous=NORMAL, `PRAGMA optimize` on open. FTS5 trigram index kept in sync by triggers.
//!
//! Concurrency: one writer connection and one reader connection, each behind a std Mutex.
//! Callers in async code should keep lock scopes short (all methods are synchronous).
pub mod schema;
pub mod queries;
pub mod search;

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;

use crate::error::Result;

pub struct Db {
    pub(crate) writer: Mutex<Connection>,
    pub(crate) reader: Mutex<Connection>,
}

/// Row to insert/update from message metadata (sync).
#[derive(Debug, Clone)]
pub struct NewMessage {
    pub account_id: String,
    pub gmail_id: String,
    pub thread_id: String,
    pub rfc_message_id: Option<String>,
    pub references_hdr: Option<String>,
    pub peer_email: String,
    pub peer_name: Option<String>,
    pub from_email: String,
    pub from_name: Option<String>,
    /// Normalized recipient addresses.
    pub to_emails: Vec<String>,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub date: i64,
    pub is_read: bool,
    pub is_outgoing: bool,
    pub has_attachments: bool,
    pub category: String,
    pub label_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct NewAttachment {
    pub gmail_attachment_id: String,
    pub filename: String,
    pub mime_type: Option<String>,
    pub size: Option<i64>,
    pub content_id: Option<String>,
}

/// Everything needed to reply to / act on a stored message.
#[derive(Debug, Clone)]
pub struct MessageRow {
    pub id: i64,
    pub gmail_id: String,
    pub account_id: String,
    pub conversation_id: i64,
    pub thread_id: String,
    pub rfc_message_id: Option<String>,
    pub references_hdr: Option<String>,
    pub from_email: String,
    pub subject: Option<String>,
    pub is_outgoing: bool,
    pub is_read: bool,
    pub body_state: i64,
    pub date: i64,
}

#[derive(Debug, Clone)]
pub struct AttachmentRow {
    pub id: i64,
    pub message_id: i64,
    pub message_gmail_id: String,
    pub account_id: String,
    pub gmail_attachment_id: String,
    pub filename: String,
    pub mime_type: Option<String>,
    pub size: Option<i64>,
    pub content_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AccountRow {
    pub id: String,
    pub email: String,
    pub display_name: Option<String>,
    pub history_id: Option<String>,
    pub watch_expires_at: Option<i64>,
    pub needs_reauth: bool,
    /// Set when the initial (1 year) metadata sync finished.
    pub initial_sync_done: bool,
}

/// Queued outgoing message (offline retry).
#[derive(Debug, Clone)]
pub struct OutboxRow {
    pub id: i64,
    pub account_id: String,
    pub conversation_id: Option<i64>,
    pub raw: Vec<u8>,
    pub thread_id: Option<String>,
    pub attempts: i64,
}

impl Db {
    /// Open (creating directories/schema as needed) at `path`.
    pub fn open(path: &Path) -> Result<Db> {
        let _ = path;
        let _: Option<Connection> = None;
        let _ = Mutex::new(());
        todo!()
    }

    /// In-memory DB for tests (shared-cache so reader/writer see the same data).
    pub fn open_in_memory() -> Result<Db> {
        todo!()
    }
}
