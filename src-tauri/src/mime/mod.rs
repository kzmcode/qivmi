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
pub fn normalize_address(addr: &str) -> String {
    let _ = addr;
    todo!()
}
