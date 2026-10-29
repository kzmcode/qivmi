//! SQLite (rusqlite, bundled). Schema per requirements §6 + `settings` and `outbox` tables.
//! WAL, synchronous=NORMAL, `PRAGMA optimize` on open. FTS5 trigram index kept in sync by triggers.
//!
//! Concurrency: one writer connection and one reader connection, each behind a std Mutex.
//! Callers in async code should keep lock scopes short (all methods are synchronous).
pub mod schema;
pub mod queries;
pub mod search;

use std::path::Path;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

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
        if let Some(dir) = path.parent() {
            crate::paths::ensure_private_dir(dir)?;
        }
        // Create privately before SQLite opens it; also repair permissions on existing DBs.
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path)?;
        crate::paths::restrict_file(path)?;
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut name = path.as_os_str().to_os_string();
            name.push(suffix);
            let sidecar = std::path::PathBuf::from(name);
            match crate::paths::restrict_file(&sidecar) {
                Ok(()) => {},
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
                Err(e) => return Err(e.into()),
            }
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let writer = Connection::open_with_flags(path, flags)?;
        writer.busy_timeout(Duration::from_millis(5000))?;
        writer.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;",
        )?;
        schema::migrate(&writer)?;
        writer.execute_batch("PRAGMA optimize;")?;
        let reader = Connection::open_with_flags(path, flags)?;
        reader.busy_timeout(Duration::from_millis(5000))?;
        reader.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA query_only=1;")?;
        Ok(Db { writer: Mutex::new(writer), reader: Mutex::new(reader) })
    }

    /// In-memory DB for tests (shared-cache so reader/writer see the same data).
    pub fn open_in_memory() -> Result<Db> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let uri = format!("file:qivmi-mem-{}-{}?mode=memory&cache=shared", std::process::id(), n);
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let writer = Connection::open_with_flags(&uri, flags)?;
        writer.busy_timeout(Duration::from_millis(5000))?;
        writer.execute_batch("PRAGMA foreign_keys=ON;")?;
        schema::migrate(&writer)?;
        let reader = Connection::open_with_flags(&uri, flags)?;
        reader.execute_batch("PRAGMA foreign_keys=ON; PRAGMA read_uncommitted=1;")?;
        Ok(Db { writer: Mutex::new(writer), reader: Mutex::new(reader) })
    }

    pub(crate) fn w(&self) -> MutexGuard<'_, Connection> {
        self.writer.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn r(&self) -> MutexGuard<'_, Connection> {
        self.reader.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Remove deleted pages and old WAL snapshots while no app reader can hold a snapshot.
    pub(crate) fn purge_deleted(&self, writer: &Connection) -> Result<()> {
        let _reader = self.r();
        writer.execute_batch("VACUUM;")?;
        let busy: i64 = writer.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 {
            return Err(crate::error::Error::Other("削除済みデータの消去を完了できませんでした。再試行してください。".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
