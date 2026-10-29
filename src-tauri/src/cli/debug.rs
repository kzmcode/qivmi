//! `qivmi debug-mime <gmail_id>` (hidden): print a message's MIME structure for diagnosing
//! decoding problems. Prints headers relevant to decoding and byte statistics, never the content.
use std::sync::Arc;

use crate::auth::AuthManager;
use crate::db::Db;
use crate::gmail::ratelimit::{RateLimiter, UNITS_PER_MINUTE};
use crate::gmail::types::{MessageFormat, MessagePart};
use crate::gmail::GmailClient;
use crate::paths;

pub fn run(gmail_id: &str) -> i32 {
    let db = match Db::open(&paths::db_path()) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("DB を開けません: {e}");
            return 1;
        }
    };
    let Some(account_id) = db.account_of_gmail_id(gmail_id).ok().flatten() else {
        eprintln!("メッセージ {gmail_id} はローカル DB にありません");
        return 1;
    };
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let http = crate::http_client();
    let auth = Arc::new(AuthManager::new(http.clone()));
    let client = GmailClient::new(account_id, http, auth, Arc::new(RateLimiter::new(UNITS_PER_MINUTE)));
    match rt.block_on(client.get_message(gmail_id, MessageFormat::Full)) {
        Ok(m) => {
            if let Some(p) = &m.payload {
                print_part(p, 0);
            }
            let body = crate::mime::parse_full(&m);
            let count = |s: &str| (s.chars().count(), s.chars().filter(|&c| c == '\u{FFFD}').count());
            let (n, bad) = count(&body.body_text);
            println!("decoded text: {n} chars, U+FFFD {bad}");
            if let Some(h) = &body.html_sanitized {
                let (n, bad) = count(h);
                println!("decoded html: {n} chars, U+FFFD {bad}");
            }
            0
        }
        Err(e) => {
            eprintln!("取得に失敗しました: {e}");
            1
        }
    }
}

fn print_part(p: &MessagePart, depth: usize) {
    let pad = "  ".repeat(depth);
    println!("{pad}- {} filename={:?}", p.mime_type, p.filename);
    for h in &p.headers {
        let n = h.name.to_ascii_lowercase();
        if n == "content-type" || n == "content-transfer-encoding" || n == "content-disposition" {
            println!("{pad}    {}: {}", h.name, h.value.replace(['\r', '\n'], " "));
        }
    }
    if let Some(b) = &p.body {
        if let Some(data) = &b.data {
            let bytes = crate::mime::parse::decode_b64_bytes(data);
            let high = bytes.iter().filter(|&&c| c >= 0x80).count();
            let esc = bytes.iter().filter(|&&c| c == 0x1b).count();
            let utf8 = std::str::from_utf8(&bytes).is_ok();
            println!(
                "{pad}    body: {} bytes, high-bit {high}, ESC {esc}, valid UTF-8 {utf8}, charset param {:?}, meta charset {:?}",
                bytes.len(),
                crate::mime::parse::charset_param(p),
                crate::mime::parse::html_meta_charset(&bytes),
            );
        } else if b.attachment_id.is_some() {
            println!("{pad}    body: attachment ({} bytes)", b.size);
        }
    }
    for c in &p.parts {
        print_part(c, depth + 1);
    }
}
