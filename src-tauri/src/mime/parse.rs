//! Parse Gmail API message JSON (format=metadata / format=full) into Qivmi's structures.
use super::normalize_address;
use super::quote::{html_to_text, split_quote, strip_html_quote};
use super::sanitize::sanitize_html;
use crate::gmail::types::{GmailMessage, MessagePart};
use base64::Engine;
use mail_parser::MessageParser;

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

// ---------------------------------------------------------------------------------------------
// Header helpers
// ---------------------------------------------------------------------------------------------

fn header<'a>(part: &'a MessagePart, name: &str) -> Option<&'a str> {
    part.headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn unfold(v: &str) -> String {
    v.replace(['\r', '\n'], "")
}

/// Parse a raw header value using mail-parser by wrapping it in a synthetic message. This
/// decodes RFC 2047 encoded-words (UTF-8, ISO-2022-JP, Shift_JIS, ...) and handles quoted names.
fn parse_with_mail_parser<T>(name: &str, value: &str, f: impl FnOnce(&mail_parser::Message) -> Option<T>) -> Option<T> {
    let raw = format!("{name}: {}\r\n\r\n", unfold(value));
    let msg = MessageParser::default().parse(raw.as_bytes())?;
    f(&msg)
}

fn parse_address_list(value: &str) -> Vec<Address> {
    let name = "To";
    let mut list: Vec<Address> = parse_with_mail_parser(name, value, |m| {
        m.to().map(|a| {
            a.iter()
                .filter_map(|addr| {
                    let email = addr.address()?;
                    let email = normalize_address(email);
                    if email.is_empty() {
                        return None;
                    }
                    Some(Address {
                        email,
                        name: addr.name().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
                    })
                })
                .collect::<Vec<_>>()
        })
    })
    .unwrap_or_default();
    if list.is_empty() && value.contains('@') {
        // Fallback: naive split.
        for piece in value.split(',') {
            let e = normalize_address(piece);
            if e.contains('@') {
                list.push(Address { email: e, name: None });
            }
        }
    }
    list
}

fn decode_subject(value: &str) -> Option<String> {
    let v = unfold(value);
    if !v.contains("=?") {
        let t = v.trim();
        return if t.is_empty() { None } else { Some(t.to_string()) };
    }
    parse_with_mail_parser("Subject", &v, |m| m.subject().map(|s| s.to_string()))
        .or(Some(v.trim().to_string()))
        .filter(|s| !s.is_empty())
}

fn parse_date_header_ms(value: &str) -> Option<i64> {
    parse_with_mail_parser("Date", value, |m| m.date().map(|d| d.to_timestamp() * 1000))
}

fn category_from_labels(labels: &[String]) -> String {
    for l in labels {
        let c = match l.as_str() {
            "CATEGORY_PROMOTIONS" => "promotions",
            "CATEGORY_SOCIAL" => "social",
            "CATEGORY_UPDATES" => "updates",
            "CATEGORY_FORUMS" => "forums",
            "CATEGORY_PERSONAL" => "primary",
            _ => continue,
        };
        return c.to_string();
    }
    "primary".to_string()
}

/// Real attachment for the `has_attachments` flag: has a filename, and is not an inline image
/// referenced by Content-ID (inline images count only if they have a filename and no Content-ID).
fn is_real_attachment(p: &MessagePart) -> bool {
    !p.filename.trim().is_empty() && header(p, "Content-ID").map_or(true, |c| c.trim().is_empty())
}

fn any_real_attachment(p: &MessagePart) -> bool {
    is_real_attachment(p) || p.parts.iter().any(any_real_attachment)
}

fn has_parts_tree(p: &MessagePart) -> bool {
    !p.parts.is_empty()
}

/// Parse a message fetched with format=metadata or format=full.
/// `self_email` is the account address (normalized).
///
/// `references` is the raw References header (whitespace-normalised), or In-Reply-To if there is
/// no References header; `rfc_message_id` is the Message-ID header including angle brackets.
pub fn parse_metadata(msg: &GmailMessage, self_email: &str) -> ParsedMetadata {
    let self_email = normalize_address(self_email);
    let empty = MessagePart::default();
    let payload = msg.payload.as_ref().unwrap_or(&empty);

    let from = header(payload, "From")
        .and_then(|v| parse_address_list(v).into_iter().next())
        .unwrap_or(Address { email: String::new(), name: None });
    let to = header(payload, "To").map(parse_address_list).unwrap_or_default();
    let cc = header(payload, "Cc").map(parse_address_list).unwrap_or_default();
    let subject = header(payload, "Subject").and_then(decode_subject);
    let rfc_message_id = header(payload, "Message-ID")
        .map(|v| unfold(v).trim().to_string())
        .filter(|v| !v.is_empty());
    let references = header(payload, "References")
        .or_else(|| header(payload, "In-Reply-To"))
        .map(|v| unfold(v).split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty());

    let date_ms = msg
        .internal_date
        .as_deref()
        .and_then(|d| d.trim().parse::<i64>().ok())
        .or_else(|| header(payload, "Date").and_then(parse_date_header_ms))
        .unwrap_or(0);

    let is_read = !msg.label_ids.iter().any(|l| l == "UNREAD");
    let is_outgoing = msg.label_ids.iter().any(|l| l == "SENT");
    let category = category_from_labels(&msg.label_ids);

    let has_attachments = if has_parts_tree(payload) {
        payload.parts.iter().any(any_real_attachment)
    } else {
        let ct = header(payload, "Content-Type").unwrap_or(payload.mime_type.as_str());
        ct.to_ascii_lowercase().contains("multipart/mixed") || payload.mime_type.eq_ignore_ascii_case("multipart/mixed")
    };

    let peer = if is_outgoing {
        to.first().cloned().or_else(|| {
            if self_email.is_empty() {
                None
            } else {
                Some(Address { email: self_email.clone(), name: None })
            }
        })
    } else if !from.email.is_empty() {
        Some(from.clone())
    } else {
        None
    };

    ParsedMetadata {
        gmail_id: msg.id.clone(),
        thread_id: msg.thread_id.clone(),
        rfc_message_id,
        references,
        from,
        to,
        cc,
        subject,
        snippet: msg.snippet.clone(),
        date_ms,
        label_ids: msg.label_ids.clone(),
        is_read,
        is_outgoing,
        category,
        has_attachments,
        peer,
    }
}

// ---------------------------------------------------------------------------------------------
// Body parsing
// ---------------------------------------------------------------------------------------------

fn decode_b64(data: &str) -> Vec<u8> {
    let cleaned: String = data
        .trim()
        .trim_end_matches('=')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    if let Ok(v) = url.decode(&cleaned) {
        return v;
    }
    base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(&cleaned)
        .unwrap_or_default()
}

fn charset_of(part: &MessagePart) -> Option<String> {
    let ct = header(part, "Content-Type")?;
    let lower = ct.to_ascii_lowercase();
    let idx = lower.find("charset")?;
    let rest = lower[idx + 7..].trim_start().strip_prefix('=')?.trim_start();
    let rest = rest.trim_start_matches('"').trim_start_matches('\'');
    let cs: String = rest
        .chars()
        .take_while(|c| !matches!(c, '"' | '\'' | ';' | ' ' | '\t' | '\r' | '\n'))
        .collect();
    if cs.is_empty() {
        None
    } else {
        Some(cs)
    }
}

pub(crate) fn decode_b64_bytes(data: &str) -> Vec<u8> {
    decode_b64(data)
}

pub(crate) fn charset_param(part: &MessagePart) -> Option<String> {
    charset_of(part)
}

/// `<meta charset=...>` / `<meta http-equiv="Content-Type" content="...; charset=...">` in the
/// first few KB of an HTML body.
pub(crate) fn html_meta_charset(bytes: &[u8]) -> Option<String> {
    let head = &bytes[..bytes.len().min(4096)];
    let lower: String = head.iter().map(|&b| if b.is_ascii() { b.to_ascii_lowercase() as char } else { ' ' }).collect();
    let mut from = 0;
    while let Some(p) = lower[from..].find("<meta") {
        let start = from + p;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &lower[start..end];
        if let Some(i) = tag.find("charset") {
            let rest = tag[i + 7..].trim_start().strip_prefix('=').map(str::trim_start);
            if let Some(rest) = rest {
                let cs: String = rest
                    .trim_start_matches(['"', '\''])
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
                    .collect();
                if !cs.is_empty() {
                    return Some(cs);
                }
            }
        }
        from = end;
    }
    None
}

/// Decode a text part. Gmail usually returns the original bytes, but for some messages it has
/// already converted the body to UTF-8 while keeping the original `charset=` (e.g. ISO-2022-JP),
/// so the declared charset cannot be trusted on its own:
/// 1. Non-ASCII bytes that form valid UTF-8 are UTF-8 (Japanese legacy text is practically never
///    valid UTF-8).
/// 2. Otherwise the declared charset, then an HTML `<meta charset>`.
/// 3. Otherwise guess among the Japanese encodings, keeping the most plausible decoding.
fn decode_text(bytes: &[u8], charset: Option<&str>, is_html: bool) -> String {
    let has_high = bytes.iter().any(|&b| b >= 0x80);
    if has_high {
        if let Ok(s) = std::str::from_utf8(bytes) {
            return s.to_string();
        }
    } else if !bytes.contains(&0x1b) {
        // Plain ASCII: every ASCII-compatible charset decodes it the same way.
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let meta = if is_html { html_meta_charset(bytes) } else { None };
    for cs in [charset.map(str::to_string), meta].into_iter().flatten() {
        let cs = cs.to_ascii_lowercase();
        if matches!(cs.as_str(), "utf-8" | "utf8" | "us-ascii" | "ascii") {
            continue;
        }
        if let Some(dec) = mail_parser::decoders::charsets::map::charset_decoder(cs.as_bytes()) {
            let out = dec(bytes);
            if !out.contains('\u{FFFD}') {
                return out;
            }
        }
    }
    // Wrong guesses show up as U+FFFD, private-use characters, or (EUC-JP read as Shift_JIS)
    // runs of half-width katakana, which real mail rarely contains.
    let replacements = |s: &str| -> usize {
        s.chars()
            .map(|c| match c {
                '\u{FFFD}' => 10,
                '\u{E000}'..='\u{F8FF}' => 5,
                '\u{FF61}'..='\u{FF9F}' => 1,
                _ => 0,
            })
            .sum()
    };
    ["iso-2022-jp", "shift_jis", "euc-jp"]
        .iter()
        .filter_map(|cs| mail_parser::decoders::charsets::map::charset_decoder(cs.as_bytes()))
        .map(|dec| dec(bytes))
        .chain(std::iter::once(String::from_utf8_lossy(bytes).into_owned()))
        .min_by_key(|s| replacements(s))
        .unwrap_or_default()
}

#[derive(Default)]
struct Collector {
    plain: Vec<String>,
    html: Vec<String>,
    attachments: Vec<ParsedAttachment>,
}

fn strip_cid(v: &str) -> String {
    v.trim().trim_start_matches('<').trim_end_matches('>').trim().to_string()
}

fn walk(part: &MessagePart, c: &mut Collector) {
    let mt = part.mime_type.to_ascii_lowercase();
    if mt.starts_with("multipart/") {
        for p in &part.parts {
            walk(p, c);
        }
        return;
    }
    let body = part.body.as_ref();
    let attachment_id = body.and_then(|b| b.attachment_id.clone()).filter(|s| !s.is_empty());
    let is_text = mt == "text/plain" || mt == "text/html";
    let has_filename = !part.filename.trim().is_empty();
    let content_id = header(part, "Content-ID").map(strip_cid).filter(|s| !s.is_empty());

    if has_filename || (attachment_id.is_some() && !is_text) || (content_id.is_some() && !is_text && attachment_id.is_some()) {
        if let Some(id) = attachment_id {
            let filename = if has_filename {
                part.filename.clone()
            } else {
                let ext = mt.rsplit('/').next().unwrap_or("bin");
                format!("{}.{}", content_id.as_deref().unwrap_or("inline"), ext)
            };
            c.attachments.push(ParsedAttachment {
                gmail_attachment_id: id,
                filename,
                mime_type: if mt.is_empty() { None } else { Some(mt) },
                size: body.map(|b| b.size),
                content_id,
            });
        }
        // message/rfc822 attachments may carry sub-parts; they are not part of this message's body.
        return;
    }
    if is_text {
        let Some(data) = body.and_then(|b| b.data.as_deref()) else { return };
        let text = decode_text(&decode_b64(data), charset_of(part).as_deref(), mt == "text/html");
        if mt == "text/plain" {
            c.plain.push(text);
        } else {
            c.html.push(text);
        }
        return;
    }
    for p in &part.parts {
        walk(p, c);
    }
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// Parse body/attachments of a message fetched with format=full.
///
/// Attachments include inline (Content-ID) images so the UI can resolve `cid:` references; they
/// carry `content_id`.
pub fn parse_full(msg: &GmailMessage) -> ParsedBody {
    let mut c = Collector::default();
    if let Some(p) = msg.payload.as_ref() {
        walk(p, &mut c);
    }
    let plain = c.plain.join("\n\n");
    let html = c.html.join("\n");
    let html_only = plain.trim().is_empty() && !html.trim().is_empty();

    let (body_text, quoted_text) = if !html_only {
        split_quote(&normalize_newlines(&plain))
    } else {
        let stripped = html_to_text(&strip_html_quote(&html));
        let base = if stripped.trim().is_empty() { html_to_text(&html) } else { stripped };
        split_quote(&base)
    };

    ParsedBody {
        body_text,
        quoted_text,
        html_sanitized: if html.trim().is_empty() { None } else { Some(sanitize_html(&html)) },
        html_only,
        attachments: c.attachments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gmail::types::{Header, MessagePartBody};

    fn h(n: &str, v: &str) -> Header {
        Header { name: n.into(), value: v.into() }
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    }

    fn text_part(mt: &str, charset: &str, bytes: &[u8]) -> MessagePart {
        MessagePart {
            mime_type: mt.into(),
            headers: vec![h("Content-Type", &format!("{mt}; charset=\"{charset}\""))],
            body: Some(MessagePartBody { attachment_id: None, size: bytes.len() as i64, data: Some(b64(bytes)) }),
            ..Default::default()
        }
    }

    fn meta_msg(headers: Vec<Header>, labels: &[&str]) -> GmailMessage {
        GmailMessage {
            id: "m1".into(),
            thread_id: "t1".into(),
            label_ids: labels.iter().map(|s| s.to_string()).collect(),
            snippet: "snip".into(),
            internal_date: Some("1775000000000".into()),
            payload: Some(MessagePart { mime_type: "multipart/alternative".into(), headers, ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn metadata_incoming() {
        let m = meta_msg(
            vec![
                h("From", "\"Foo, Inc.\" <Foo+news@Example.com>"),
                h("To", "Me <me@gmail.com>, other@x.com"),
                h("Cc", "=?UTF-8?B?5bGx55Sw5aSq6YOO?= <yamada@x.jp>"),
                h("Subject", "=?UTF-8?B?44GT44KT44Gr44Gh44Gv?="),
                h("Message-ID", "<abc@mail.example.com>"),
                h("References", "<a@x>\r\n <b@x>"),
            ],
            &["INBOX", "UNREAD", "CATEGORY_PROMOTIONS"],
        );
        let p = parse_metadata(&m, "me@gmail.com");
        assert_eq!(p.from.email, "foo@example.com");
        assert_eq!(p.from.name.as_deref(), Some("Foo, Inc."));
        assert_eq!(p.to.len(), 2);
        assert_eq!(p.to[1].email, "other@x.com");
        assert_eq!(p.to[1].name, None);
        assert_eq!(p.cc[0].name.as_deref(), Some("山田太郎"));
        assert_eq!(p.subject.as_deref(), Some("こんにちは"));
        assert_eq!(p.rfc_message_id.as_deref(), Some("<abc@mail.example.com>"));
        assert_eq!(p.references.as_deref(), Some("<a@x> <b@x>"));
        assert_eq!(p.date_ms, 1775000000000);
        assert!(!p.is_read);
        assert!(!p.is_outgoing);
        assert_eq!(p.category, "promotions");
        assert_eq!(p.peer.unwrap().email, "foo@example.com");
        assert!(!p.has_attachments);
    }

    #[test]
    fn metadata_outgoing_and_self() {
        let m = meta_msg(vec![h("From", "me@gmail.com"), h("To", "Bob <bob@x.com>")], &["SENT"]);
        let p = parse_metadata(&m, "me@gmail.com");
        assert!(p.is_outgoing && p.is_read);
        assert_eq!(p.category, "primary");
        assert_eq!(p.peer.unwrap().email, "bob@x.com");

        let m = meta_msg(vec![h("From", "me@gmail.com"), h("To", "me@gmail.com")], &["SENT", "INBOX"]);
        let p = parse_metadata(&m, "me@gmail.com");
        assert_eq!(p.peer.unwrap().email, "me@gmail.com");

        let m = meta_msg(vec![h("From", "me@gmail.com")], &["SENT"]);
        assert_eq!(parse_metadata(&m, "me@gmail.com").peer.unwrap().email, "me@gmail.com");
    }

    #[test]
    fn metadata_attachment_heuristic_and_date_fallback() {
        let mut m = meta_msg(
            vec![h("From", "a@b.com"), h("Content-Type", "multipart/mixed; boundary=x"), h("Date", "Wed, 1 Apr 2026 10:24:00 +0900")],
            &[],
        );
        m.internal_date = None;
        m.payload.as_mut().unwrap().mime_type = "multipart/mixed".into();
        let p = parse_metadata(&m, "me@gmail.com");
        assert!(p.has_attachments);
        assert_eq!(p.date_ms, 1775006640000);
    }

    #[test]
    fn full_plain_and_html_with_quote_and_attachment() {
        let plain = "了解です。\r\n\r\n2026年4月1日(水) 10:24 山田太郎 <a@b.com>:\r\n> 明日どう？\r\n";
        let html = "<div>了解です。</div><div class=\"gmail_quote\"><blockquote>明日どう？</blockquote></div><script>x()</script>";
        let payload = MessagePart {
            mime_type: "multipart/mixed".into(),
            parts: vec![
                MessagePart {
                    mime_type: "multipart/alternative".into(),
                    parts: vec![text_part("text/plain", "UTF-8", plain.as_bytes()), text_part("text/html", "UTF-8", html.as_bytes())],
                    ..Default::default()
                },
                MessagePart {
                    mime_type: "application/pdf".into(),
                    filename: "資料.pdf".into(),
                    headers: vec![h("Content-ID", "<cid1@x>")],
                    body: Some(MessagePartBody { attachment_id: Some("ATT1".into()), size: 1234, data: None }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let msg = GmailMessage { id: "m".into(), payload: Some(payload), ..Default::default() };
        let b = parse_full(&msg);
        assert_eq!(b.body_text, "了解です。");
        assert!(b.quoted_text.unwrap().contains("明日どう？"));
        assert!(!b.html_only);
        assert!(!b.html_sanitized.unwrap().contains("script"));
        assert_eq!(b.attachments.len(), 1);
        assert_eq!(b.attachments[0].gmail_attachment_id, "ATT1");
        assert_eq!(b.attachments[0].filename, "資料.pdf");
        assert_eq!(b.attachments[0].content_id.as_deref(), Some("cid1@x"));
        assert_eq!(b.attachments[0].size, Some(1234));

        let mut m2 = meta_msg(vec![], &[]);
        m2.payload = msg.payload.clone();
        // has Content-ID so does not count as a real attachment
        assert!(!parse_metadata(&m2, "me@gmail.com").has_attachments);
    }

    #[test]
    fn full_html_only() {
        let html = "<html><body><p>Hello <b>there</b></p><div class=\"gmail_quote\">On x wrote:<blockquote>old</blockquote></div></body></html>";
        let msg = GmailMessage {
            id: "m".into(),
            payload: Some(text_part("text/html", "UTF-8", html.as_bytes())),
            ..Default::default()
        };
        let b = parse_full(&msg);
        assert!(b.html_only);
        assert_eq!(b.body_text, "Hello there");
        assert!(b.html_sanitized.is_some());
    }

    #[test]
    fn full_iso_2022_jp_and_padding() {
        // "こんにちは" in ISO-2022-JP
        let bytes: &[u8] = b"\x1b$B$3$s$K$A$O\x1b(B";
        let mut part = text_part("text/plain", "ISO-2022-JP", bytes);
        // padded base64url
        part.body.as_mut().unwrap().data = Some(format!("{}=", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)));
        let msg = GmailMessage { id: "m".into(), payload: Some(part), ..Default::default() };
        assert_eq!(parse_full(&msg).body_text, "こんにちは");
    }

    #[test]
    fn utf8_body_with_stale_iso_2022_jp_charset() {
        // Seen from Gmail: the body is already UTF-8 but the header still says ISO-2022-JP.
        let text = "カード利用お知らせメール";
        assert_eq!(decode_text(text.as_bytes(), Some("iso-2022-jp"), false), text);
        assert_eq!(decode_text(text.as_bytes(), Some("shift_jis"), false), text);
    }

    #[test]
    fn charset_fallbacks() {
        let text = "楽天カード株式会社";
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode(text);
        let (euc, _, _) = encoding_rs::EUC_JP.encode(text);
        let (jis, _, _) = encoding_rs::ISO_2022_JP.encode(text);
        // Correctly declared charsets still work.
        assert_eq!(decode_text(&sjis, Some("Shift_JIS"), false), text);
        // No charset declared: guessed.
        assert_eq!(decode_text(&sjis, None, false), text);
        assert_eq!(decode_text(&euc, None, false), text);
        assert_eq!(decode_text(&jis, None, false), text);
        // Wrong charset declared: falls back to the guess.
        assert_eq!(decode_text(&euc, Some("iso-2022-jp"), false), text);
        // HTML with only a <meta charset>.
        let mut html = b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=EUC-JP\"></head><body>".to_vec();
        html.extend_from_slice(&euc);
        assert!(decode_text(&html, None, true).ends_with(text));
        assert_eq!(decode_text(b"plain ascii", Some("iso-2022-jp"), false), "plain ascii");
    }

    #[test]
    fn full_shift_jis() {
        // "日本語" in Shift_JIS
        let bytes: &[u8] = &[0x93, 0xfa, 0x96, 0x7b, 0x8c, 0xea];
        let msg = GmailMessage { id: "m".into(), payload: Some(text_part("text/plain", "Shift_JIS", bytes)), ..Default::default() };
        assert_eq!(parse_full(&msg).body_text, "日本語");
    }
}
