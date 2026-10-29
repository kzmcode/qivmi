//! Build outgoing RFC 822 messages (multipart/alternative text + HTML, related inline images,
//! mixed attachments) with mail-builder.
use crate::error::Error;
use mail_builder::headers::address::Address;
use mail_builder::mime::MimePart;
use mail_builder::MessageBuilder;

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

/// Collapse CR/LF and other control characters to spaces so a header value can never start a
/// new header line (e.g. a received subject decoded to "x\r\nBcc: attacker@…" being reused in a
/// reply).
fn single_line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// Validate a bare address: no whitespace/control chars or address-list syntax.
fn check_address(a: &str) -> crate::error::Result<()> {
    let a = a.trim();
    let bad = a.is_empty()
        || a.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';' | '"'))
        || a.matches('@').count() != 1;
    if bad {
        return Err(Error::Invalid(format!("メールアドレスの形式が正しくありません: {}", single_line(a))));
    }
    Ok(())
}

/// MIME type tokens only (type/subtype with RFC 6838 restricted-name chars).
pub(crate) fn safe_mime(mt: &str) -> Option<&str> {
    let mt = mt.trim();
    let (t, sub) = mt.split_once('/')?;
    let ok = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "!#$&-^_.+".contains(c));
    (ok(t) && ok(sub)).then_some(mt)
}

fn strip_angle(s: &str) -> &str {
    s.trim().trim_start_matches('<').trim_end_matches('>').trim()
}

/// Split a space separated id list; angle brackets are optional on input.
fn id_list(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|t| strip_angle(t).to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn random_hex() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn addr_list(items: &[String]) -> Address<'_> {
    Address::new_list(
        items
            .iter()
            .map(|a| Address::new_address(None::<&str>, a.trim()))
            .collect(),
    )
}

/// Build an RFC 822 message. Structure (wrappers omitted when unneeded):
/// `multipart/mixed[ multipart/related[ multipart/alternative[text, html], inline… ], attachments… ]`.
/// Message-ID is `<random-hex@domain-of-from-address>`. Date is added by mail-builder (now).
/// `in_reply_to` / `references` accept ids with or without angle brackets.
pub fn build_message(mail: &OutgoingMail) -> crate::error::Result<Vec<u8>> {
    if mail.from_email.trim().is_empty() {
        return Err(Error::Invalid("from address is empty".into()));
    }
    if mail.to.iter().chain(mail.cc.iter()).all(|a| a.trim().is_empty()) {
        return Err(Error::Invalid("no recipients".into()));
    }
    check_address(&mail.from_email)?;
    for a in mail.to.iter().chain(mail.cc.iter()).filter(|a| !a.trim().is_empty()) {
        check_address(a)?;
    }
    let subject = single_line(&mail.subject);
    let from_name = mail.from_name.as_deref().map(single_line);
    let domain = mail
        .from_email
        .rsplit_once('@')
        .map(|(_, d)| d.trim())
        .filter(|d| !d.is_empty())
        .unwrap_or("qivmi.local");
    let mut b = MessageBuilder::new()
        .from(Address::new_address(
            from_name.as_deref().filter(|n| !n.is_empty()),
            mail.from_email.trim(),
        ))
        .subject(subject.as_str())
        .message_id(format!("{}@{}", random_hex(), domain));
    if !mail.to.is_empty() {
        b = b.to(addr_list(&mail.to));
    }
    if !mail.cc.is_empty() {
        b = b.cc(addr_list(&mail.cc));
    }
    if let Some(irt) = mail.in_reply_to.as_deref() {
        let ids = id_list(irt);
        if !ids.is_empty() {
            b = b.in_reply_to(ids);
        }
    }
    if let Some(refs) = mail.references.as_deref() {
        let ids = id_list(refs);
        if !ids.is_empty() {
            b = b.references(ids);
        }
    }

    let alt = MimePart::new(
        "multipart/alternative",
        vec![
            MimePart::new("text/plain", mail.text.as_str()),
            MimePart::new("text/html", mail.html.as_str()),
        ],
    );
    let body = if mail.inline_images.is_empty() {
        alt
    } else {
        let mut parts = vec![alt];
        for img in &mail.inline_images {
            let cid = img
                .content_id
                .as_deref()
                .map(strip_angle)
                .filter(|c| !c.is_empty() && !c.chars().any(|ch| ch.is_control() || ch.is_whitespace()))
                .map(|c| c.to_string())
                .unwrap_or_else(|| format!("{}@qivmi.local", random_hex()));
            parts.push(
                MimePart::new(safe_mime(&img.mime_type).unwrap_or("application/octet-stream").to_string(), img.data.as_slice())
                    .inline()
                    .cid(cid),
            );
        }
        MimePart::new("multipart/related", parts)
    };
    let body = if mail.attachments.is_empty() {
        body
    } else {
        let mut parts = vec![body];
        for a in &mail.attachments {
            let mt = safe_mime(&a.mime_type).map(str::to_string).unwrap_or_else(|| guess_mime(&a.filename));
            let filename = single_line(&a.filename);
            parts.push(MimePart::new(mt, a.data.as_slice()).attachment(filename));
        }
        MimePart::new("multipart/mixed", parts)
    };
    b.body(body)
        .write_to_vec()
        .map_err(|e| Error::Other(format!("failed to build message: {e}")))
}

/// Guess MIME type from a filename extension (small built-in table; default application/octet-stream).
pub fn guess_mime(filename: &str) -> String {
    let ext = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "key" => "application/vnd.apple.keynote",
        "numbers" => "application/vnd.apple.numbers",
        "pages" => "application/vnd.apple.pages",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple(to: &str, subject: &str) -> OutgoingMail {
        OutgoingMail {
            from_email: "a@b.com".into(),
            from_name: Some("A\r\nBcc: x@evil.com".into()),
            to: vec![to.into()],
            cc: vec![],
            subject: subject.into(),
            text: "t".into(),
            html: "<p>t</p>".into(),
            in_reply_to: None,
            references: None,
            inline_images: vec![],
            attachments: vec![],
        }
    }

    #[test]
    fn header_injection_is_neutralized() {
        let raw = build_message(&simple("x@y.com", "Re: hi\r\nBcc: evil@z.com")).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.lines().any(|l| l.to_ascii_lowercase().starts_with("bcc:")), "{text}");
        assert!(build_message(&simple("x@y.com\r\nBcc: evil@z.com", "s")).is_err());
        assert!(build_message(&simple("a@b, c@d", "s")).is_err());
    }
    use mail_parser::{MessageParser, MimeHeaders};

    fn base() -> OutgoingMail {
        OutgoingMail {
            from_email: "me@example.com".into(),
            from_name: Some("山田 太郎".into()),
            to: vec!["a@b.com".into(), "c@d.com".into()],
            cc: vec!["e@f.com".into()],
            subject: "Re: 日本語の件名".into(),
            text: "こんにちは\nworld".into(),
            html: "<p>こんにちは <img src=\"cid:img1\"></p>".into(),
            in_reply_to: Some("<parent@x.com>".into()),
            references: Some("<root@x.com> <parent@x.com>".into()),
            inline_images: vec![],
            attachments: vec![],
        }
    }

    #[test]
    fn simple_alternative() {
        let raw = build_message(&base()).unwrap();
        let m = MessageParser::default().parse(&raw).unwrap();
        assert_eq!(m.subject(), Some("Re: 日本語の件名"));
        let from = m.from().unwrap().first().unwrap();
        assert_eq!(from.name(), Some("山田 太郎"));
        assert_eq!(from.address(), Some("me@example.com"));
        assert_eq!(m.to().unwrap().iter().count(), 2);
        assert_eq!(m.cc().unwrap().iter().count(), 1);
        assert_eq!(m.in_reply_to().as_text(), Some("parent@x.com"));
        assert_eq!(m.references().as_text_list().map(|v| v.len()), Some(2));
        assert!(m.message_id().unwrap().ends_with("@example.com"));
        assert!(m.date().is_some());
        assert_eq!(m.body_text(0).unwrap().trim(), "こんにちは\nworld");
        assert!(m.body_html(0).unwrap().contains("cid:img1"));
        assert_eq!(m.attachment_count(), 0);
    }

    #[test]
    fn full_structure() {
        let mut mail = base();
        mail.inline_images.push(OutgoingPart {
            filename: "i.png".into(),
            mime_type: "image/png".into(),
            data: vec![1, 2, 3, 4],
            content_id: Some("img1".into()),
        });
        mail.attachments.push(OutgoingPart {
            filename: "資料 final.pdf".into(),
            mime_type: "application/pdf".into(),
            data: b"%PDF-1.4 hello".to_vec(),
            content_id: None,
        });
        let raw = build_message(&mail).unwrap();
        let text = String::from_utf8_lossy(&raw).to_string();
        assert!(text.contains("multipart/mixed"));
        assert!(text.contains("multipart/related"));
        assert!(text.contains("multipart/alternative"));
        let m = MessageParser::default().parse(&raw).unwrap();
        let att: Vec<_> = m.attachments().collect();
        assert!(att.iter().any(|p| p.attachment_name() == Some("資料 final.pdf")));
        assert!(att.iter().any(|p| p.content_id() == Some("img1")));
        let pdf = att.iter().find(|p| p.attachment_name().is_some()).unwrap();
        assert_eq!(pdf.contents(), b"%PDF-1.4 hello");
    }

    #[test]
    fn rejects_empty() {
        let mut mail = base();
        mail.to.clear();
        mail.cc.clear();
        assert!(build_message(&mail).is_err());
    }

    #[test]
    fn mime_table() {
        assert_eq!(guess_mime("a.PDF"), "application/pdf");
        assert_eq!(guess_mime("a.jpeg"), "image/jpeg");
        assert_eq!(guess_mime("noext"), "application/octet-stream");
        assert_eq!(guess_mime("x.numbers"), "application/vnd.apple.numbers");
    }
}
