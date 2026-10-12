//! Build outgoing RFC 822 messages (multipart/alternative text + HTML, related inline images,
//! mixed attachments) with mail-builder.

#[derive(Debug, Clone)]
pub struct OutgoingPart {
    pub filename: String,
    pub mime_type: String,
    pub data: Vec<u8>,
    /// Some(cid) for inline images referenced as `cid:` from the HTML.
    pub content_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OutgoingMail {
    pub from_email: String,
    pub from_name: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub text: String,
    pub html: String,
    /// Message-ID of the message being replied to.
    pub in_reply_to: Option<String>,
    /// References chain (space separated) — parent's References + parent's Message-ID.
    pub references: Option<String>,
    pub inline_images: Vec<OutgoingPart>,
    pub attachments: Vec<OutgoingPart>,
}

pub fn build_message(mail: &OutgoingMail) -> crate::error::Result<Vec<u8>> {
    let _ = mail;
    todo!()
}

/// Guess MIME type from a filename extension (small built-in table; default application/octet-stream).
pub fn guess_mime(filename: &str) -> String {
    let _ = filename;
    todo!()
}
