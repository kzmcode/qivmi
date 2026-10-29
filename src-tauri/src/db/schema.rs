//! DDL + migrations (PRAGMA user_version).
use rusqlite::Connection;

use crate::error::Result;

pub const CURRENT_VERSION: i64 = 5;

const V1: &str = r#"
CREATE TABLE accounts (
  id               TEXT PRIMARY KEY,
  email            TEXT NOT NULL UNIQUE,
  display_name     TEXT,
  history_id       TEXT,
  watch_expires_at INTEGER,
  needs_reauth     INTEGER NOT NULL DEFAULT 0,
  initial_sync_done INTEGER NOT NULL DEFAULT 0,
  created_at       INTEGER NOT NULL
);

CREATE TABLE conversations (
  id              INTEGER PRIMARY KEY,
  account_id      TEXT NOT NULL REFERENCES accounts(id),
  peer_email      TEXT NOT NULL,
  peer_name       TEXT,
  last_message_at INTEGER NOT NULL,
  last_snippet    TEXT,
  unread_count    INTEGER NOT NULL DEFAULT 0,
  is_muted        INTEGER NOT NULL DEFAULT 0,
  allow_remote_images INTEGER NOT NULL DEFAULT 0,
  avatar_path     TEXT,
  UNIQUE (account_id, peer_email)
);
CREATE INDEX idx_conv_sort ON conversations(account_id, (unread_count > 0) DESC, last_message_at DESC);

CREATE TABLE messages (
  id              INTEGER PRIMARY KEY,
  gmail_id        TEXT NOT NULL,
  account_id      TEXT NOT NULL REFERENCES accounts(id),
  conversation_id INTEGER NOT NULL REFERENCES conversations(id),
  thread_id       TEXT NOT NULL,
  rfc_message_id  TEXT,
  references_hdr  TEXT,
  from_email      TEXT NOT NULL,
  from_name       TEXT,
  to_emails       TEXT,
  subject         TEXT,
  snippet         TEXT,
  body_text       TEXT,
  quoted_text     TEXT,
  body_html_zstd  BLOB,
  html_only       INTEGER NOT NULL DEFAULT 0,
  body_state      INTEGER NOT NULL DEFAULT 0,
  date            INTEGER NOT NULL,
  is_read         INTEGER NOT NULL,
  is_outgoing     INTEGER NOT NULL,
  has_attachments INTEGER NOT NULL,
  category        TEXT,
  label_ids       TEXT,
  UNIQUE (account_id, gmail_id)
);
CREATE INDEX idx_msg_conv_date ON messages(conversation_id, date);
CREATE INDEX idx_msg_acct_date ON messages(account_id, date);
CREATE INDEX idx_msg_unread    ON messages(account_id, is_read) WHERE is_read = 0;
CREATE INDEX idx_msg_body_todo ON messages(account_id, date DESC) WHERE body_state = 0;

CREATE TABLE attachments (
  id              INTEGER PRIMARY KEY,
  message_id      INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  gmail_attachment_id TEXT NOT NULL,
  filename        TEXT NOT NULL,
  mime_type       TEXT,
  size            INTEGER,
  content_id      TEXT
);
CREATE INDEX idx_att_msg ON attachments(message_id);

CREATE TABLE drafts (
  conversation_id INTEGER PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
  content_json    TEXT NOT NULL,
  updated_at      INTEGER NOT NULL
);

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE outbox (
  id              INTEGER PRIMARY KEY,
  account_id      TEXT NOT NULL,
  conversation_id INTEGER,
  raw             BLOB NOT NULL,
  thread_id       TEXT,
  attempts        INTEGER NOT NULL DEFAULT 0,
  created_at      INTEGER NOT NULL
);

CREATE VIRTUAL TABLE messages_fts USING fts5(
  subject, body_text, from_name, from_email,
  content='messages', content_rowid='id',
  tokenize='trigram'
);

CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
  INSERT INTO messages_fts(rowid, subject, body_text, from_name, from_email)
  VALUES (new.id, new.subject, new.body_text, new.from_name, new.from_email);
END;
CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
  INSERT INTO messages_fts(messages_fts, rowid, subject, body_text, from_name, from_email)
  VALUES ('delete', old.id, old.subject, old.body_text, old.from_name, old.from_email);
END;
CREATE TRIGGER messages_au AFTER UPDATE OF subject, body_text, from_name, from_email ON messages BEGIN
  INSERT INTO messages_fts(messages_fts, rowid, subject, body_text, from_name, from_email)
  VALUES ('delete', old.id, old.subject, old.body_text, old.from_name, old.from_email);
  INSERT INTO messages_fts(rowid, subject, body_text, from_name, from_email)
  VALUES (new.id, new.subject, new.body_text, new.from_name, new.from_email);
END;
"#;

/// Bring the schema up to `CURRENT_VERSION`.
pub fn migrate(conn: &Connection) -> Result<()> {
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if v < 1 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(V1)?;
        tx.commit()?;
        conn.execute_batch("PRAGMA user_version = 1")?;
    }
    if v < 2 {
        // Rebuild removes old FTS tombstones. FTS secure-delete covers future index updates.
        conn.execute_batch("INSERT INTO messages_fts(messages_fts) VALUES('rebuild');
            INSERT INTO messages_fts(messages_fts, rank) VALUES('secure-delete', 1);
            VACUUM;")?;
        let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 {
            return Err(crate::error::Error::Other("既存 DB の消去処理を完了できませんでした".into()));
        }
        conn.execute_batch("PRAGMA user_version = 2;")?;
    }
    if v < 3 {
        // Bodies decoded with a stale charset (Gmail had already converted them to UTF-8) were
        // stored as U+FFFD runs. Mark them for re-download; the sync body task refetches them.
        conn.execute_batch(
            "UPDATE messages SET body_state = 0 WHERE body_state <> 0 AND instr(body_text, char(65533)) > 0;
             PRAGMA user_version = 3;",
        )?;
    }
    if v < 4 {
        // Messages trashed or marked spam in Gmail used to stay visible with the label.
        conn.execute_batch(
            "DELETE FROM attachments WHERE message_id IN
               (SELECT id FROM messages WHERE label_ids LIKE '%\"TRASH\"%' OR label_ids LIKE '%\"SPAM\"%');
             DELETE FROM messages WHERE label_ids LIKE '%\"TRASH\"%' OR label_ids LIKE '%\"SPAM\"%';
             PRAGMA user_version = 4;",
        )?;
    }
    if v < 5 {
        // Stored HTML lost its <style> blocks; re-download HTML bodies so they keep their CSS.
        conn.execute_batch(
            "UPDATE messages SET body_state = 0 WHERE body_state <> 0 AND body_html_zstd IS NOT NULL;
             PRAGMA user_version = 5;",
        )?;
    }
    Ok(())
}
