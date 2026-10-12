/// Split reply text into (main, quoted). Detects `>` lines, "On … wrote:" / "… のメッセージ:" /
/// "…に…が書きました:" style headers, "-----Original Message-----", and returns everything from
/// the first such marker to the end as the quoted part (trailing signature lines after quotes are
/// kept in quoted as well). Returns (text, None) if no quote is found.
pub fn split_quote(text: &str) -> (String, Option<String>) {
    let _ = text;
    todo!()
}

/// Remove Gmail's `<div class="gmail_quote">` / `<blockquote>` from HTML for the text fallback.
pub fn strip_html_quote(html: &str) -> String {
    let _ = html;
    todo!()
}
