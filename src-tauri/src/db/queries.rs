//! CRUD queries.
use super::*;
use crate::models::*;

impl Db {
    // ---- accounts ----
    pub fn upsert_account(&self, id: &str, email: &str, display_name: Option<&str>) -> Result<()> { let _ = (id, email, display_name); todo!() }
    pub fn list_accounts(&self) -> Result<Vec<AccountRow>> { todo!() }
    pub fn get_account(&self, id: &str) -> Result<Option<AccountRow>> { let _ = id; todo!() }
    pub fn set_history_id(&self, account_id: &str, history_id: &str) -> Result<()> { let _ = (account_id, history_id); todo!() }
    pub fn set_needs_reauth(&self, account_id: &str, v: bool) -> Result<()> { let _ = (account_id, v); todo!() }
    pub fn set_initial_sync_done(&self, account_id: &str, v: bool) -> Result<()> { let _ = (account_id, v); todo!() }
    pub fn set_watch_expires_at(&self, account_id: &str, ms: Option<i64>) -> Result<()> { let _ = (account_id, ms); todo!() }
    /// Deletes the account and all of its conversations/messages/attachments/drafts/outbox.
    pub fn delete_account(&self, account_id: &str) -> Result<()> { let _ = account_id; todo!() }

    // ---- conversations ----
    /// Conversations for the list. A conversation is visible if it has at least one message whose
    /// category is not in `hidden_categories`; last_message_at / snippet / unread_count are
    /// computed over visible messages only. Sort: muted last; then unread>0 first; then
    /// last_message_at desc. `query.filter` matches peer_name/peer_email (case-insensitive LIKE).
    pub fn list_conversations(&self, account_id: &str, hidden_categories: &[String], query: &ConversationQuery) -> Result<Vec<ConversationSummary>> { let _ = (account_id, hidden_categories, query); todo!() }
    pub fn get_conversation(&self, id: i64) -> Result<Option<ConversationSummary>> { let _ = id; todo!() }
    pub fn find_conversation(&self, account_id: &str, peer_email: &str) -> Result<Option<i64>> { let _ = (account_id, peer_email); todo!() }
    pub fn set_muted(&self, conversation_id: i64, muted: bool) -> Result<()> { let _ = (conversation_id, muted); todo!() }
    pub fn set_allow_remote_images(&self, conversation_id: i64, allow: bool) -> Result<()> { let _ = (conversation_id, allow); todo!() }
    /// Total unread across all accounts excluding muted conversations and hidden categories (Dock badge).
    pub fn unread_total(&self, hidden_categories: &[String]) -> Result<i64> { let _ = hidden_categories; todo!() }

    // ---- messages ----
    /// Insert (creating the conversation for peer if needed; updating peer_name when given) or,
    /// if (account_id, gmail_id) exists, update labels/is_read/category only.
    /// Keeps conversations.last_message_at/last_snippet/unread_count denormalized columns updated.
    /// Returns (message_id, conversation_id, inserted).
    pub fn upsert_message(&self, m: &NewMessage) -> Result<(i64, i64, bool)> { let _ = m; todo!() }
    /// Bulk variant in a single transaction (initial sync). Returns same tuples in order.
    pub fn upsert_messages(&self, ms: &[NewMessage]) -> Result<Vec<(i64, i64, bool)>> { let _ = ms; todo!() }
    /// Store fetched body: body_text (quote removed), quoted text, zstd(html), html_only flag,
    /// attachments (replacing existing rows); sets body_state=1 and has_attachments.
    pub fn set_message_body(&self, message_id: i64, body_text: &str, quoted_text: Option<&str>, html: Option<&str>, html_only: bool, attachments: &[NewAttachment]) -> Result<()> { let _ = (message_id, body_text, quoted_text, html, html_only, attachments); todo!() }
    /// Page of messages older than `before` (or newest when None), returned ascending by date.
    pub fn get_messages_page(&self, conversation_id: i64, before: Option<&MessageCursor>, limit: i64) -> Result<MessagePage> { let _ = (conversation_id, before, limit); todo!() }
    /// `limit/2` messages before and after `message_id` (inclusive), ascending.
    pub fn get_messages_around(&self, message_id: i64, limit: i64) -> Result<MessagePage> { let _ = (message_id, limit); todo!() }
    /// Messages newer than cursor (ascending) — used to append new mail to an open chat.
    pub fn get_messages_after(&self, conversation_id: i64, after: &MessageCursor, limit: i64) -> Result<MessagePage> { let _ = (conversation_id, after, limit); todo!() }
    pub fn get_message(&self, message_id: i64) -> Result<Option<MessageRow>> { let _ = message_id; todo!() }
    pub fn get_message_by_gmail_id(&self, account_id: &str, gmail_id: &str) -> Result<Option<MessageRow>> { let _ = (account_id, gmail_id); todo!() }
    /// Decompressed sanitized HTML.
    pub fn get_message_html(&self, message_id: i64) -> Result<Option<String>> { let _ = message_id; todo!() }
    /// Messages with body_state=0, newest first. If conversation_id given, only that conversation.
    pub fn messages_needing_body(&self, account_id: &str, conversation_id: Option<i64>, limit: i64) -> Result<Vec<(i64, String)>> { let _ = (account_id, conversation_id, limit); todo!() }
    pub fn count_messages(&self, account_id: &str) -> Result<i64> { let _ = account_id; todo!() }
    pub fn oldest_message_date(&self, conversation_id: i64) -> Result<Option<i64>> { let _ = conversation_id; todo!() }
    /// Existing gmail ids among `gmail_ids` for the account.
    pub fn existing_gmail_ids(&self, account_id: &str, gmail_ids: &[String]) -> Result<Vec<String>> { let _ = (account_id, gmail_ids); todo!() }
    /// Update labels from history (label_ids = full current label set). Recomputes is_read and
    /// category and the conversation's unread_count. Returns conversation_id if found.
    pub fn update_labels(&self, account_id: &str, gmail_id: &str, label_ids: &[String]) -> Result<Option<i64>> { let _ = (account_id, gmail_id, label_ids); todo!() }
    /// Returns conversation_id if found.
    pub fn delete_message(&self, account_id: &str, gmail_id: &str) -> Result<Option<i64>> { let _ = (account_id, gmail_id); todo!() }
    /// Mark given local message ids read; returns gmail ids that were unread (for batchModify).
    pub fn mark_read(&self, message_ids: &[i64]) -> Result<Vec<String>> { let _ = message_ids; todo!() }
    /// Reply target: newest incoming message in the conversation (fallback newest of any).
    pub fn reply_target(&self, conversation_id: i64) -> Result<Option<MessageRow>> { let _ = conversation_id; todo!() }
    /// gmail_ids of messages in account dated >= since_ms (for 404 history fallback reconciliation).
    pub fn gmail_ids_since(&self, account_id: &str, since_ms: i64) -> Result<Vec<String>> { let _ = (account_id, since_ms); todo!() }

    // ---- attachments ----
    pub fn get_attachment(&self, attachment_id: i64) -> Result<Option<AttachmentRow>> { let _ = attachment_id; todo!() }
    pub fn attachments_for_message(&self, message_id: i64) -> Result<Vec<AttachmentRow>> { let _ = message_id; todo!() }

    // ---- drafts ----
    pub fn save_draft(&self, conversation_id: i64, content_json: &str) -> Result<()> { let _ = (conversation_id, content_json); todo!() }
    pub fn get_draft(&self, conversation_id: i64) -> Result<Option<Draft>> { let _ = conversation_id; todo!() }
    pub fn delete_draft(&self, conversation_id: i64) -> Result<()> { let _ = conversation_id; todo!() }

    // ---- settings (key/value JSON) ----
    pub fn get_settings(&self) -> Result<Settings> { todo!() }
    pub fn save_settings(&self, s: &Settings) -> Result<()> { let _ = s; todo!() }

    // ---- outbox (offline send retry) ----
    pub fn outbox_push(&self, account_id: &str, conversation_id: Option<i64>, raw: &[u8], thread_id: Option<&str>) -> Result<i64> { let _ = (account_id, conversation_id, raw, thread_id); todo!() }
    pub fn outbox_list(&self) -> Result<Vec<OutboxRow>> { todo!() }
    pub fn outbox_remove(&self, id: i64) -> Result<()> { let _ = id; todo!() }
    pub fn outbox_bump_attempts(&self, id: i64) -> Result<()> { let _ = id; todo!() }

    // ---- maintenance ----
    pub fn optimize(&self) -> Result<()> { todo!() }
}
