//! MIME parsing (Gmail payload trees), quote detection, HTML sanitization and outgoing message
//! generation.
pub mod parse;
pub mod quote;
pub mod sanitize;
pub mod build;

pub use build::{build_message, OutgoingMail, OutgoingPart};
pub use parse::{parse_full, parse_metadata, ParsedBody, ParsedMetadata, ParsedAttachment, Address};
pub use quote::split_quote;
pub use sanitize::{block_remote_resources, sanitize_html};

/// Lowercase, strip `+tag` sub-address. "Foo+bar@Example.com" → "foo@example.com".
/// Also accepts `Name <addr>` / `<addr>` forms (angle brackets are stripped).
pub fn normalize_address(addr: &str) -> String {
    let mut s = addr.trim();
    if let (Some(l), Some(r)) = (s.rfind('<'), s.rfind('>')) {
        if l < r {
            s = s[l + 1..r].trim();
        }
    }
    let s = s.trim_matches(|c| c == '<' || c == '>' || c == '"' || c == '\'').trim();
    let lower = s.to_lowercase();
    match lower.rsplit_once('@') {
        Some((local, domain)) => {
            let local = local.split('+').next().unwrap_or(local);
            format!("{local}@{domain}")
        }
        None => lower,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize() {
        assert_eq!(normalize_address(" Foo+bar@Example.com "), "foo@example.com");
        assert_eq!(normalize_address("<A@B.com>"), "a@b.com");
        assert_eq!(normalize_address("Taro <Taro+x@B.com>"), "taro@b.com");
        assert_eq!(normalize_address("plain"), "plain");
    }
}
