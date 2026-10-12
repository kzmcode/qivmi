/// Sanitize untrusted email HTML with ammonia: no scripts, event handlers, forms, iframes,
/// objects; keep inline styles and tables; links get target=_blank rel=noopener.
/// `cid:` image sources are kept (resolved at display time).
pub fn sanitize_html(html: &str) -> String {
    let _ = html;
    todo!()
}

/// Rewrite remote (http/https) resources in already-sanitized HTML so they don't load
/// (img src, srcset, background, CSS url()). Returns (html, blocked_count).
pub fn block_remote_resources(html: &str) -> (String, usize) {
    let _ = html;
    todo!()
}
