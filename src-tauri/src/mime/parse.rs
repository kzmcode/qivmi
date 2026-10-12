use crate::gmail::types::GmailMessage;

#[derive(Debug, Clone, PartialEq)]
pub struct Address {
    /// Normalized (see `normalize_address`).
    pub email: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ParsedMetadata {
    pub gmail_id: String,
    pub thread_id: String,
    pub rfc_message_id: Option<String>,
    /// References header + Message-ID chain (raw string, space separated ids).
    pub references: Option<String>,
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: Option<String>,
    pub snippet: String,
    /// internalDate (ms).
    pub date_ms: i64,
    pub label_ids: Vec<String>,
    /// !labels.contains("UNREAD")
    pub is_read: bool,
    /// labels.contains("SENT")
    pub is_outgoing: bool,
    /// "primary" | "promotions" | "social" | "updates" | "forums" from CATEGORY_* labels (default "primary").
    pub category: String,
    /// Heuristic from Content-Type multipart/mixed (metadata) or real parts (full).
    pub has_attachments: bool,
    /// Peer address for grouping: From for incoming, first To for outgoing (falls back to self
    /// address when no To). None if it cannot be determined.
    pub peer: Option<Address>,
}

#[derive(Debug, Clone)]
pub struct ParsedAttachment {
    pub gmail_attachment_id: String,
    pub filename: String,
    pub mime_type: Option<String>,
    pub size: Option<i64>,
    pub content_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedBody {
    /// Text without quoted part (display + FTS). From text/plain, or html→text when HTML only.
    pub body_text: String,
    pub quoted_text: Option<String>,
    /// Sanitized HTML (remote resources still present; blocked at display time).
    pub html_sanitized: Option<String>,
    /// No text/plain part existed.
    pub html_only: bool,
    pub attachments: Vec<ParsedAttachment>,
}

/// Parse a message fetched with format=metadata or format=full.
/// `self_email` is the account address (normalized).
pub fn parse_metadata(msg: &GmailMessage, self_email: &str) -> ParsedMetadata {
    let _ = (msg, self_email);
    todo!()
}

/// Parse body/attachments of a message fetched with format=full.
pub fn parse_full(msg: &GmailMessage) -> ParsedBody {
    let _ = msg;
    todo!()
}
