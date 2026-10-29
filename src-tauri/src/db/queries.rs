//! CRUD queries.
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};

use super::*;
use crate::models::*;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Gmail label list -> category name.
fn category_from_labels(labels: &[String]) -> &'static str {
    let has = |l: &str| labels.iter().any(|x| x == l);
    if has("CATEGORY_PROMOTIONS") {
        "promotions"
    } else if has("CATEGORY_SOCIAL") {
        "social"
    } else if has("CATEGORY_UPDATES") {
        "updates"
    } else if has("CATEGORY_FORUMS") {
        "forums"
    } else {
        "primary"
    }
}

fn hidden_json(hidden: &[String]) -> String {
    serde_json::to_string(hidden).unwrap_or_else(|_| "[]".into())
}

/// Escape `%`, `_` and `\` for use with `LIKE ... ESCAPE '\'`.
pub(crate) fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

const CONV_COLS: &str = "id, account_id, peer_email, peer_name, last_message_at, last_snippet, unread_count, is_muted, allow_remote_images";

fn conv_from_row(r: &Row) -> rusqlite::Result<ConversationSummary> {
    Ok(ConversationSummary {
        id: r.get(0)?,
        account_id: r.get(1)?,
        peer_email: r.get(2)?,
        peer_name: r.get(3)?,
        last_message_at: r.get(4)?,
        last_snippet: r.get(5)?,
        unread_count: r.get(6)?,
        is_muted: r.get::<_, i64>(7)? != 0,
        allow_remote_images: r.get::<_, i64>(8)? != 0,
    })
}

const MSG_ROW_COLS: &str = "id, gmail_id, account_id, conversation_id, thread_id, rfc_message_id, references_hdr, from_email, subject, is_outgoing, is_read, body_state, date";

fn msg_row_from_row(r: &Row) -> rusqlite::Result<MessageRow> {
    Ok(MessageRow {
        id: r.get(0)?,
        gmail_id: r.get(1)?,
        account_id: r.get(2)?,
        conversation_id: r.get(3)?,
        thread_id: r.get(4)?,
        rfc_message_id: r.get(5)?,
        references_hdr: r.get(6)?,
        from_email: r.get(7)?,
        subject: r.get(8)?,
        is_outgoing: r.get::<_, i64>(9)? != 0,
        is_read: r.get::<_, i64>(10)? != 0,
        body_state: r.get(11)?,
        date: r.get(12)?,
    })
}

const ATT_COLS: &str = "a.id, a.message_id, m.gmail_id, m.account_id, a.gmail_attachment_id, a.filename, a.mime_type, a.size, a.content_id";

fn att_from_row(r: &Row) -> rusqlite::Result<AttachmentRow> {
    Ok(AttachmentRow {
        id: r.get(0)?,
        message_id: r.get(1)?,
        message_gmail_id: r.get(2)?,
        account_id: r.get(3)?,
        gmail_attachment_id: r.get(4)?,
        filename: r.get(5)?,
        mime_type: r.get(6)?,
        size: r.get(7)?,
        content_id: r.get(8)?,
    })
}

const VIEW_COLS: &str = "id, gmail_id, thread_id, from_email, from_name, subject, snippet, body_text, quoted_text, body_html_zstd IS NOT NULL, html_only, body_state, date, is_read, is_outgoing";

fn view_from_row(r: &Row) -> rusqlite::Result<MessageView> {
    Ok(MessageView {
        id: r.get(0)?,
        gmail_id: r.get(1)?,
        thread_id: r.get(2)?,
        from_email: r.get(3)?,
        from_name: r.get(4)?,
        subject: r.get(5)?,
        snippet: r.get(6)?,
        body_text: r.get(7)?,
        quoted_text: r.get(8)?,
        has_html: r.get::<_, i64>(9)? != 0,
        html_only: r.get::<_, i64>(10)? != 0,
        body_state: r.get(11)?,
        date: r.get(12)?,
        is_read: r.get::<_, i64>(13)? != 0,
        is_outgoing: r.get::<_, i64>(14)? != 0,
        attachments: Vec::new(),
    })
}

fn fill_attachments(conn: &Connection, msgs: &mut [MessageView]) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, filename, mime_type, size, content_id FROM attachments WHERE message_id = ?1 ORDER BY id",
    )?;
    for m in msgs.iter_mut() {
        m.attachments = stmt
            .query_map([m.id], |r| {
                Ok(AttachmentInfo {
                    id: r.get(0)?,
                    filename: r.get(1)?,
                    mime_type: r.get(2)?,
                    size: r.get(3)?,
                    content_id: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
    }
    Ok(())
}

/// Recompute the denormalized columns of a conversation from all of its messages.
fn refresh_conversation(conn: &Connection, conv_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE conversations SET
           unread_count = (SELECT COUNT(*) FROM messages WHERE conversation_id = ?1 AND is_read = 0),
           last_message_at = COALESCE((SELECT MAX(date) FROM messages WHERE conversation_id = ?1), last_message_at),
           last_snippet = COALESCE((SELECT snippet FROM messages WHERE conversation_id = ?1 ORDER BY date DESC, id DESC LIMIT 1), last_snippet)
         WHERE id = ?1",
        [conv_id],
    )?;
    Ok(())
}

fn upsert_inner(conn: &Connection, m: &NewMessage) -> Result<(i64, i64, bool)> {
    let labels_json = serde_json::to_string(&m.label_ids)?;
    let existing: Option<(i64, i64)> = conn
        .query_row(
            "SELECT id, conversation_id FROM messages WHERE account_id = ?1 AND gmail_id = ?2",
            params![m.account_id, m.gmail_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((id, conv)) = existing {
        conn.execute(
            "UPDATE messages SET label_ids = ?1, is_read = ?2, category = ?3 WHERE id = ?4",
            params![labels_json, m.is_read as i64, m.category, id],
        )?;
        refresh_conversation(conn, conv)?;
        return Ok((id, conv, false));
    }
    let name = m.peer_name.as_deref().filter(|s| !s.is_empty());
    let conv: i64 = conn.query_row(
        "INSERT INTO conversations (account_id, peer_email, peer_name, last_message_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(account_id, peer_email) DO UPDATE SET peer_name = COALESCE(?3, peer_name)
         RETURNING id",
        params![m.account_id, m.peer_email, name, m.date],
        |r| r.get(0),
    )?;
    let to_json = serde_json::to_string(&m.to_emails)?;
    conn.execute(
        "INSERT INTO messages (gmail_id, account_id, conversation_id, thread_id, rfc_message_id, references_hdr,
            from_email, from_name, to_emails, subject, snippet, date, is_read, is_outgoing, has_attachments,
            category, label_ids)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
        params![
            m.gmail_id, m.account_id, conv, m.thread_id, m.rfc_message_id, m.references_hdr,
            m.from_email, m.from_name, to_json, m.subject, m.snippet, m.date, m.is_read as i64,
            m.is_outgoing as i64, m.has_attachments as i64, m.category, labels_json
        ],
    )?;
    let id = conn.last_insert_rowid();
    conn.execute(
        "UPDATE conversations SET
           unread_count = unread_count + ?2,
           last_snippet = CASE WHEN ?3 >= last_message_at THEN ?4 ELSE last_snippet END,
           last_message_at = MAX(last_message_at, ?3)
         WHERE id = ?1",
        params![conv, (!m.is_read) as i64, m.date, m.snippet],
    )?;
    Ok((id, conv, true))
}

impl Db {
    // ---- accounts ----
    pub fn upsert_account(&self, id: &str, email: &str, display_name: Option<&str>) -> Result<()> {
        self.w().execute(
            "INSERT INTO accounts (id, email, display_name, created_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET email = excluded.email,
               display_name = COALESCE(excluded.display_name, display_name)",
            params![id, email, display_name, now_ms()],
        )?;
        Ok(())
    }

    const ACCOUNT_COLS: &'static str =
        "id, email, display_name, history_id, watch_expires_at, needs_reauth, initial_sync_done";

    fn account_from_row(r: &Row) -> rusqlite::Result<AccountRow> {
        Ok(AccountRow {
            id: r.get(0)?,
            email: r.get(1)?,
            display_name: r.get(2)?,
            history_id: r.get(3)?,
            watch_expires_at: r.get(4)?,
            needs_reauth: r.get::<_, i64>(5)? != 0,
            initial_sync_done: r.get::<_, i64>(6)? != 0,
        })
    }

    pub fn list_accounts(&self) -> Result<Vec<AccountRow>> {
        let c = self.r();
        let mut st = c.prepare(&format!("SELECT {} FROM accounts ORDER BY created_at, id", Self::ACCOUNT_COLS))?;
        let rows = st.query_map([], Self::account_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_account(&self, id: &str) -> Result<Option<AccountRow>> {
        let c = self.r();
        Ok(c.query_row(
            &format!("SELECT {} FROM accounts WHERE id = ?1", Self::ACCOUNT_COLS),
            [id],
            Self::account_from_row,
        )
        .optional()?)
    }

    pub fn account_of_gmail_id(&self, gmail_id: &str) -> Result<Option<String>> {
        let c = self.r();
        Ok(c.query_row("SELECT account_id FROM messages WHERE gmail_id = ?1", [gmail_id], |r| r.get(0)).optional()?)
    }

    pub fn set_history_id(&self, account_id: &str, history_id: &str) -> Result<()> {
        self.w().execute("UPDATE accounts SET history_id = ?2 WHERE id = ?1", params![account_id, history_id])?;
        Ok(())
    }

    pub fn set_needs_reauth(&self, account_id: &str, v: bool) -> Result<()> {
        self.w().execute("UPDATE accounts SET needs_reauth = ?2 WHERE id = ?1", params![account_id, v as i64])?;
        Ok(())
    }

    pub fn set_initial_sync_done(&self, account_id: &str, v: bool) -> Result<()> {
        self.w().execute("UPDATE accounts SET initial_sync_done = ?2 WHERE id = ?1", params![account_id, v as i64])?;
        Ok(())
    }

    pub fn set_watch_expires_at(&self, account_id: &str, ms: Option<i64>) -> Result<()> {
        self.w().execute("UPDATE accounts SET watch_expires_at = ?2 WHERE id = ?1", params![account_id, ms])?;
        Ok(())
    }

    /// Deletes the account and all of its conversations/messages/attachments/drafts/outbox.
    pub fn delete_account(&self, account_id: &str) -> Result<()> {
        let mut c = self.w();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM drafts WHERE conversation_id IN (SELECT id FROM conversations WHERE account_id = ?1)", [account_id])?;
        tx.execute("DELETE FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE account_id = ?1)", [account_id])?;
        tx.execute("DELETE FROM messages WHERE account_id = ?1", [account_id])?;
        tx.execute("DELETE FROM conversations WHERE account_id = ?1", [account_id])?;
        tx.execute("DELETE FROM outbox WHERE account_id = ?1", [account_id])?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", [account_id])?;
        tx.commit()?;
        self.purge_deleted(&c)?;
        Ok(())
    }

    // ---- conversations ----
    /// Conversations for the list. A conversation is visible if it has at least one message whose
    /// category is not in `hidden_categories`; last_message_at / snippet / unread_count are
    /// computed over visible messages only. Sort: muted last; then last_message_at desc
    /// (read/unread does not affect the order). `query.filter` matches peer_name/peer_email (case-insensitive LIKE).
    pub fn list_conversations(&self, account_id: &str, hidden_categories: &[String], query: &ConversationQuery) -> Result<Vec<ConversationSummary>> {
        let hidden = hidden_json(hidden_categories);
        let filter = query
            .filter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", like_escape(s)));
        let c = self.r();
        let mut st = c.prepare_cached(
            "WITH vis AS (
               SELECT conversation_id, MAX(date) AS last_at, SUM(is_read = 0) AS unread
               FROM messages
               WHERE account_id = ?1 AND COALESCE(category, 'primary') NOT IN (SELECT value FROM json_each(?2))
               GROUP BY conversation_id
             )
             SELECT c.id, c.account_id, c.peer_email, c.peer_name, vis.last_at,
                    (SELECT m.snippet FROM messages m
                      WHERE m.conversation_id = c.id
                        AND COALESCE(m.category, 'primary') NOT IN (SELECT value FROM json_each(?2))
                      ORDER BY m.date DESC, m.id DESC LIMIT 1),
                    vis.unread, c.is_muted, c.allow_remote_images
             FROM conversations c JOIN vis ON vis.conversation_id = c.id
             WHERE c.account_id = ?1
               AND (?3 IS NULL OR c.peer_name LIKE ?3 ESCAPE '\\' OR c.peer_email LIKE ?3 ESCAPE '\\')
             ORDER BY c.is_muted ASC, vis.last_at DESC, c.id DESC",
        )?;
        let rows = st
            .query_map(params![account_id, hidden, filter], conv_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_conversation(&self, id: i64) -> Result<Option<ConversationSummary>> {
        let c = self.r();
        Ok(c.query_row(&format!("SELECT {CONV_COLS} FROM conversations WHERE id = ?1"), [id], conv_from_row).optional()?)
    }

    pub fn find_conversation(&self, account_id: &str, peer_email: &str) -> Result<Option<i64>> {
        let c = self.r();
        Ok(c.query_row(
            "SELECT id FROM conversations WHERE account_id = ?1 AND peer_email = ?2",
            params![account_id, peer_email],
            |r| r.get(0),
        )
        .optional()?)
    }

    pub fn set_muted(&self, conversation_id: i64, muted: bool) -> Result<()> {
        self.w().execute("UPDATE conversations SET is_muted = ?2 WHERE id = ?1", params![conversation_id, muted as i64])?;
        Ok(())
    }

    pub fn set_allow_remote_images(&self, conversation_id: i64, allow: bool) -> Result<()> {
        self.w().execute("UPDATE conversations SET allow_remote_images = ?2 WHERE id = ?1", params![conversation_id, allow as i64])?;
        Ok(())
    }

    /// Total unread across all accounts excluding muted conversations and hidden categories (Dock badge).
    pub fn unread_total(&self, hidden_categories: &[String]) -> Result<i64> {
        let hidden = hidden_json(hidden_categories);
        let c = self.r();
        Ok(c.query_row(
            "SELECT COUNT(*) FROM messages m JOIN conversations c ON c.id = m.conversation_id
             WHERE m.is_read = 0 AND c.is_muted = 0
               AND COALESCE(m.category, 'primary') NOT IN (SELECT value FROM json_each(?1))",
            [hidden],
            |r| r.get(0),
        )?)
    }

    // ---- messages ----
    /// Insert (creating the conversation for peer if needed; updating peer_name when given) or,
    /// if (account_id, gmail_id) exists, update labels/is_read/category only.
    /// Keeps conversations.last_message_at/last_snippet/unread_count denormalized columns updated.
    /// Returns (message_id, conversation_id, inserted).
    pub fn upsert_message(&self, m: &NewMessage) -> Result<(i64, i64, bool)> {
        let mut c = self.w();
        let tx = c.transaction()?;
        let r = upsert_inner(&tx, m)?;
        tx.commit()?;
        Ok(r)
    }

    /// Bulk variant in a single transaction (initial sync). Returns same tuples in order.
    pub fn upsert_messages(&self, ms: &[NewMessage]) -> Result<Vec<(i64, i64, bool)>> {
        let mut c = self.w();
        let tx = c.transaction()?;
        let mut out = Vec::with_capacity(ms.len());
        for m in ms {
            out.push(upsert_inner(&tx, m)?);
        }
        tx.commit()?;
        Ok(out)
    }

    /// Store fetched body: body_text (quote removed), quoted text, zstd(html), html_only flag,
    /// attachments (replacing existing rows); sets body_state=1 and has_attachments.
    pub fn set_message_body(&self, message_id: i64, body_text: &str, quoted_text: Option<&str>, html: Option<&str>, html_only: bool, attachments: &[NewAttachment]) -> Result<()> {
        let compressed = match html {
            Some(h) => Some(zstd::encode_all(h.as_bytes(), 3)?),
            None => None,
        };
        let mut c = self.w();
        let tx = c.transaction()?;
        tx.execute(
            "UPDATE messages SET body_text = ?2, quoted_text = ?3, body_html_zstd = ?4, html_only = ?5,
               body_state = 1, has_attachments = ?6 WHERE id = ?1",
            params![message_id, body_text, quoted_text, compressed, html_only as i64, (!attachments.is_empty()) as i64],
        )?;
        tx.execute("DELETE FROM attachments WHERE message_id = ?1", [message_id])?;
        {
            let mut st = tx.prepare(
                "INSERT INTO attachments (message_id, gmail_attachment_id, filename, mime_type, size, content_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for a in attachments {
                st.execute(params![message_id, a.gmail_attachment_id, a.filename, a.mime_type, a.size, a.content_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn query_views(conn: &Connection, sql_tail: &str, p: &[&dyn rusqlite::ToSql]) -> Result<Vec<MessageView>> {
        let mut st = conn.prepare_cached(&format!("SELECT {VIEW_COLS} FROM messages {sql_tail}"))?;
        let rows = st.query_map(params_from_iter(p.iter()), view_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Page of messages older than `before` (or newest when None), returned ascending by date.
    pub fn get_messages_page(&self, conversation_id: i64, before: Option<&MessageCursor>, limit: i64) -> Result<MessagePage> {
        let limit = limit.max(1);
        let c = self.r();
        let mut rows = match before {
            Some(cur) => Self::query_views(
                &c,
                "WHERE conversation_id = ?1 AND (date, id) < (?2, ?3) ORDER BY date DESC, id DESC LIMIT ?4",
                &[&conversation_id, &cur.date, &cur.id, &(limit + 1)],
            )?,
            None => Self::query_views(
                &c,
                "WHERE conversation_id = ?1 ORDER BY date DESC, id DESC LIMIT ?2",
                &[&conversation_id, &(limit + 1)],
            )?,
        };
        let has_more_before = rows.len() as i64 > limit;
        rows.truncate(limit as usize);
        rows.reverse();
        fill_attachments(&c, &mut rows)?;
        Ok(MessagePage { messages: rows, has_more_before, has_more_after: false })
    }

    /// `limit/2` messages before and after `message_id` (inclusive), ascending.
    pub fn get_messages_around(&self, message_id: i64, limit: i64) -> Result<MessagePage> {
        let half = (limit / 2).max(1);
        let c = self.r();
        let (conv, date): (i64, i64) = c
            .query_row("SELECT conversation_id, date FROM messages WHERE id = ?1", [message_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| crate::error::Error::NotFound(format!("message {message_id}")))?;
        // Older (strictly before the target), newest first.
        let mut before = Self::query_views(
            &c,
            "WHERE conversation_id = ?1 AND (date, id) < (?2, ?3) ORDER BY date DESC, id DESC LIMIT ?4",
            &[&conv, &date, &message_id, &(half + 1)],
        )?;
        let has_more_before = before.len() as i64 > half;
        before.truncate(half as usize);
        before.reverse();
        // Target and newer, ascending.
        let mut after = Self::query_views(
            &c,
            "WHERE conversation_id = ?1 AND (date, id) >= (?2, ?3) ORDER BY date ASC, id ASC LIMIT ?4",
            &[&conv, &date, &message_id, &(half + 2)],
        )?;
        let has_more_after = after.len() as i64 > half + 1;
        after.truncate((half + 1) as usize);
        before.extend(after);
        fill_attachments(&c, &mut before)?;
        Ok(MessagePage { messages: before, has_more_before, has_more_after })
    }

    /// Messages newer than cursor (ascending) — used to append new mail to an open chat.
    pub fn get_messages_after(&self, conversation_id: i64, after: &MessageCursor, limit: i64) -> Result<MessagePage> {
        let limit = limit.max(1);
        let c = self.r();
        let mut rows = Self::query_views(
            &c,
            "WHERE conversation_id = ?1 AND (date, id) > (?2, ?3) ORDER BY date ASC, id ASC LIMIT ?4",
            &[&conversation_id, &after.date, &after.id, &(limit + 1)],
        )?;
        let has_more_after = rows.len() as i64 > limit;
        rows.truncate(limit as usize);
        fill_attachments(&c, &mut rows)?;
        let has_more_before: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE conversation_id = ?1 AND (date, id) <= (?2, ?3))",
            params![conversation_id, after.date, after.id],
            |r| r.get(0),
        )?;
        Ok(MessagePage { messages: rows, has_more_before, has_more_after })
    }

    pub fn get_message(&self, message_id: i64) -> Result<Option<MessageRow>> {
        let c = self.r();
        Ok(c.query_row(&format!("SELECT {MSG_ROW_COLS} FROM messages WHERE id = ?1"), [message_id], msg_row_from_row).optional()?)
    }

    pub fn get_message_by_gmail_id(&self, account_id: &str, gmail_id: &str) -> Result<Option<MessageRow>> {
        let c = self.r();
        Ok(c.query_row(
            &format!("SELECT {MSG_ROW_COLS} FROM messages WHERE account_id = ?1 AND gmail_id = ?2"),
            params![account_id, gmail_id],
            msg_row_from_row,
        )
        .optional()?)
    }

    /// Decompressed sanitized HTML.
    pub fn get_message_html(&self, message_id: i64) -> Result<Option<String>> {
        let c = self.r();
        let blob: Option<Vec<u8>> = c
            .query_row("SELECT body_html_zstd FROM messages WHERE id = ?1", [message_id], |r| r.get(0))
            .optional()?
            .flatten();
        match blob {
            None => Ok(None),
            Some(b) => {
                let raw = zstd::decode_all(&b[..])?;
                Ok(Some(String::from_utf8_lossy(&raw).into_owned()))
            }
        }
    }

    /// Messages with body_state=0, newest first. If conversation_id given, only that conversation.
    pub fn messages_needing_body(&self, account_id: &str, conversation_id: Option<i64>, limit: i64) -> Result<Vec<(i64, String)>> {
        let c = self.r();
        let rows = match conversation_id {
            Some(cid) => {
                let mut st = c.prepare_cached(
                    "SELECT id, gmail_id FROM messages WHERE account_id = ?1 AND body_state = 0 AND conversation_id = ?2
                     ORDER BY date DESC, id DESC LIMIT ?3",
                )?;
                let v = st.query_map(params![account_id, cid, limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
                v
            }
            None => {
                let mut st = c.prepare_cached(
                    "SELECT id, gmail_id FROM messages WHERE account_id = ?1 AND body_state = 0
                     ORDER BY date DESC, id DESC LIMIT ?2",
                )?;
                let v = st.query_map(params![account_id, limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
                v
            }
        };
        Ok(rows)
    }

    pub fn count_messages(&self, account_id: &str) -> Result<i64> {
        let c = self.r();
        Ok(c.query_row("SELECT COUNT(*) FROM messages WHERE account_id = ?1", [account_id], |r| r.get(0))?)
    }

    pub fn oldest_message_date(&self, conversation_id: i64) -> Result<Option<i64>> {
        let c = self.r();
        Ok(c.query_row("SELECT MIN(date) FROM messages WHERE conversation_id = ?1", [conversation_id], |r| r.get(0))?)
    }

    /// Existing gmail ids among `gmail_ids` for the account.
    pub fn existing_gmail_ids(&self, account_id: &str, gmail_ids: &[String]) -> Result<Vec<String>> {
        let c = self.r();
        let mut out = Vec::new();
        let mut st = c.prepare_cached("SELECT 1 FROM messages WHERE account_id = ?1 AND gmail_id = ?2")?;
        for g in gmail_ids {
            if st.exists(params![account_id, g])? {
                out.push(g.clone());
            }
        }
        Ok(out)
    }

    /// Update labels from history (label_ids = full current label set). Recomputes is_read and
    /// category and the conversation's unread_count. Returns conversation_id if found.
    pub fn update_labels(&self, account_id: &str, gmail_id: &str, label_ids: &[String]) -> Result<Option<i64>> {
        let is_read = !label_ids.iter().any(|l| l == "UNREAD");
        let category = category_from_labels(label_ids);
        let json = serde_json::to_string(label_ids)?;
        let mut c = self.w();
        let tx = c.transaction()?;
        let conv: Option<i64> = tx
            .query_row(
                "SELECT conversation_id FROM messages WHERE account_id = ?1 AND gmail_id = ?2",
                params![account_id, gmail_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(conv) = conv {
            tx.execute(
                "UPDATE messages SET label_ids = ?3, is_read = ?4, category = ?5 WHERE account_id = ?1 AND gmail_id = ?2",
                params![account_id, gmail_id, json, is_read as i64, category],
            )?;
            refresh_conversation(&tx, conv)?;
        }
        tx.commit()?;
        Ok(conv)
    }

    /// Returns conversation_id if found.
    pub fn delete_message(&self, account_id: &str, gmail_id: &str) -> Result<Option<i64>> {
        let mut c = self.w();
        let tx = c.transaction()?;
        let found: Option<(i64, i64)> = tx
            .query_row(
                "SELECT id, conversation_id FROM messages WHERE account_id = ?1 AND gmail_id = ?2",
                params![account_id, gmail_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, conv)) = found {
            tx.execute("DELETE FROM attachments WHERE message_id = ?1", [id])?;
            tx.execute("DELETE FROM messages WHERE id = ?1", [id])?;
            refresh_conversation(&tx, conv)?;
        }
        tx.commit()?;
        Ok(found.map(|f| f.1))
    }

    pub fn unread_message_ids(&self, conversation_id: i64) -> Result<Vec<i64>> {
        let c = self.r();
        let mut st = c.prepare("SELECT id FROM messages WHERE conversation_id = ?1 AND is_read = 0")?;
        let ids = st.query_map([conversation_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(ids)
    }

    pub fn message_ids_of_conversation(&self, conversation_id: i64) -> Result<Vec<i64>> {
        let c = self.r();
        let mut st = c.prepare("SELECT id FROM messages WHERE conversation_id = ?1")?;
        let ids = st.query_map([conversation_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(ids)
    }

    /// Remove a conversation (and its draft) once its last message is gone. Returns true if removed.
    pub fn delete_conversation_if_empty(&self, conversation_id: i64) -> Result<bool> {
        let mut c = self.w();
        let tx = c.transaction()?;
        let empty: bool = tx.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM messages WHERE conversation_id = ?1)",
            [conversation_id],
            |r| r.get(0),
        )?;
        if empty {
            tx.execute("DELETE FROM drafts WHERE conversation_id = ?1", [conversation_id])?;
            tx.execute("DELETE FROM conversations WHERE id = ?1", [conversation_id])?;
        }
        tx.commit()?;
        Ok(empty)
    }

    /// Mark given local message ids read; returns gmail ids that were unread (for batchModify).
    pub fn mark_read(&self, message_ids: &[i64]) -> Result<Vec<String>> {
        let mut c = self.w();
        let tx = c.transaction()?;
        let mut gmail_ids = Vec::new();
        let mut convs: Vec<i64> = Vec::new();
        for id in message_ids {
            let row: Option<(String, i64)> = tx
                .query_row(
                    "SELECT gmail_id, conversation_id FROM messages WHERE id = ?1 AND is_read = 0",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((g, conv)) = row {
                tx.execute("UPDATE messages SET is_read = 1 WHERE id = ?1", [id])?;
                gmail_ids.push(g);
                if !convs.contains(&conv) {
                    convs.push(conv);
                }
            }
        }
        for conv in convs {
            refresh_conversation(&tx, conv)?;
        }
        tx.commit()?;
        Ok(gmail_ids)
    }

    /// Reply target: newest incoming message in the conversation (fallback newest of any).
    pub fn reply_target(&self, conversation_id: i64) -> Result<Option<MessageRow>> {
        let c = self.r();
        let incoming = c
            .query_row(
                &format!("SELECT {MSG_ROW_COLS} FROM messages WHERE conversation_id = ?1 AND is_outgoing = 0 ORDER BY date DESC, id DESC LIMIT 1"),
                [conversation_id],
                msg_row_from_row,
            )
            .optional()?;
        if incoming.is_some() {
            return Ok(incoming);
        }
        Ok(c.query_row(
            &format!("SELECT {MSG_ROW_COLS} FROM messages WHERE conversation_id = ?1 ORDER BY date DESC, id DESC LIMIT 1"),
            [conversation_id],
            msg_row_from_row,
        )
        .optional()?)
    }

    /// gmail_ids of messages in account dated >= since_ms (for 404 history fallback reconciliation).
    pub fn gmail_ids_since(&self, account_id: &str, since_ms: i64) -> Result<Vec<String>> {
        let c = self.r();
        let mut st = c.prepare_cached("SELECT gmail_id FROM messages WHERE account_id = ?1 AND date >= ?2")?;
        let v = st.query_map(params![account_id, since_ms], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    }

    // ---- attachments ----
    pub fn get_attachment(&self, attachment_id: i64) -> Result<Option<AttachmentRow>> {
        let c = self.r();
        Ok(c.query_row(
            &format!("SELECT {ATT_COLS} FROM attachments a JOIN messages m ON m.id = a.message_id WHERE a.id = ?1"),
            [attachment_id],
            att_from_row,
        )
        .optional()?)
    }

    pub fn attachments_for_message(&self, message_id: i64) -> Result<Vec<AttachmentRow>> {
        let c = self.r();
        let mut st = c.prepare(&format!(
            "SELECT {ATT_COLS} FROM attachments a JOIN messages m ON m.id = a.message_id WHERE a.message_id = ?1 ORDER BY a.id"
        ))?;
        let v = st.query_map([message_id], att_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    // ---- drafts ----
    pub fn save_draft(&self, conversation_id: i64, content_json: &str) -> Result<()> {
        self.w().execute(
            "INSERT INTO drafts (conversation_id, content_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(conversation_id) DO UPDATE SET content_json = excluded.content_json, updated_at = excluded.updated_at",
            params![conversation_id, content_json, now_ms()],
        )?;
        Ok(())
    }

    pub fn get_draft(&self, conversation_id: i64) -> Result<Option<Draft>> {
        let c = self.r();
        Ok(c.query_row(
            "SELECT conversation_id, content_json, updated_at FROM drafts WHERE conversation_id = ?1",
            [conversation_id],
            |r| Ok(Draft { conversation_id: r.get(0)?, content_json: r.get(1)?, updated_at: r.get(2)? }),
        )
        .optional()?)
    }

    pub fn delete_draft(&self, conversation_id: i64) -> Result<()> {
        self.w().execute("DELETE FROM drafts WHERE conversation_id = ?1", [conversation_id])?;
        Ok(())
    }

    // ---- settings (key/value JSON) ----
    pub fn get_settings(&self) -> Result<Settings> {
        let c = self.r();
        let v: Option<String> = c
            .query_row("SELECT value FROM settings WHERE key = 'settings'", [], |r| r.get(0))
            .optional()?;
        Ok(v.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let json = serde_json::to_string(s)?;
        self.w().execute(
            "INSERT INTO settings (key, value) VALUES ('settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [json],
        )?;
        Ok(())
    }

    // ---- outbox (offline send retry) ----
    pub fn outbox_push(&self, account_id: &str, conversation_id: Option<i64>, raw: &[u8], thread_id: Option<&str>) -> Result<i64> {
        let c = self.w();
        c.execute(
            "INSERT INTO outbox (account_id, conversation_id, raw, thread_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![account_id, conversation_id, raw, thread_id, now_ms()],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn outbox_list(&self) -> Result<Vec<OutboxRow>> {
        let c = self.r();
        let mut st = c.prepare("SELECT id, account_id, conversation_id, raw, thread_id, attempts FROM outbox ORDER BY id")?;
        let v = st
            .query_map([], |r| {
                Ok(OutboxRow {
                    id: r.get(0)?,
                    account_id: r.get(1)?,
                    conversation_id: r.get(2)?,
                    raw: r.get(3)?,
                    thread_id: r.get(4)?,
                    attempts: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    pub fn outbox_remove(&self, id: i64) -> Result<()> {
        self.w().execute("DELETE FROM outbox WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn outbox_bump_attempts(&self, id: i64) -> Result<()> {
        self.w().execute("UPDATE outbox SET attempts = attempts + 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- maintenance ----
    pub fn optimize(&self) -> Result<()> {
        self.w().execute_batch("PRAGMA optimize;")?;
        Ok(())
    }
}
