//! Quote detection for plain text replies and quote stripping / text conversion for HTML.

fn is_colon_end(s: &str) -> bool {
    s.ends_with(':') || s.ends_with('：')
}

fn has_date_like(s: &str) -> bool {
    s.contains('年')
        || s.contains('月')
        || (s.chars().filter(|c| c.is_ascii_digit()).count() >= 4
            && (s.contains('/') || s.contains(':') || s.contains(',')))
}

/// "On ... wrote:" / Japanese attribution lines (single logical line).
fn is_attribution(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || t.chars().count() > 300 {
        return false;
    }
    let lower = t.to_lowercase();
    if lower.starts_with("on ") && (lower.ends_with("wrote:") || lower.ends_with("wrote：")) {
        return true;
    }
    if lower.starts_with("le ") && lower.ends_with("a écrit :") {
        return true;
    }
    if !is_colon_end(t) {
        return false;
    }
    if t.ends_with("のメッセージ:") || t.ends_with("のメッセージ：") {
        return true;
    }
    if t.contains("書きました") {
        return true;
    }
    // Gmail (ja): `2026年4月1日(水) 10:24 山田太郎 <a@b.com>:`
    t.contains('@') && has_date_like(t)
}

fn is_separator_line(line: &str) -> bool {
    let t = line.trim();
    if t.len() < 3 {
        return false;
    }
    let lower = t.to_lowercase();
    let dashes = t.chars().take_while(|c| *c == '-' || *c == '_' || *c == '=').count();
    dashes >= 3
        && (lower.contains("original message")
            || lower.contains("forwarded message")
            || t.contains("元のメッセージ")
            || t.contains("原文")
            || t.contains("転送メッセージ")
            || t.contains("返信元"))
}

fn is_underscore_rule(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 10 && t.chars().all(|c| c == '_')
}

fn header_key(line: &str) -> Option<String> {
    let t = line.trim_start_matches(|c: char| c == '*' || c.is_whitespace());
    let idx = t.find(|c| c == ':' || c == '：')?;
    let key = t[..idx].trim_end_matches('*').trim().to_lowercase();
    Some(key)
}

fn is_outlook_block(lines: &[&str], i: usize) -> bool {
    match header_key(lines[i]).as_deref() {
        Some("from") | Some("差出人") | Some("送信者") => {}
        _ => return false,
    }
    let mut has_date = false;
    let mut has_other = false;
    for l in lines.iter().skip(i + 1).take(5) {
        match header_key(l).as_deref() {
            Some("sent") | Some("date") | Some("送信日時") | Some("日付") | Some("送信") => has_date = true,
            Some("to") | Some("宛先") | Some("subject") | Some("件名") | Some("cc") => has_other = true,
            _ => {}
        }
    }
    has_date && has_other
}

fn is_wrap_start(line: &str) -> bool {
    let l = line.trim().to_lowercase();
    l.starts_with("on ") || l.starts_with("le ") || l.chars().next().map_or(false, |c| c.is_ascii_digit())
}

/// Split reply text into (main, quoted). Detects `>` lines, "On … wrote:" / "… のメッセージ:" /
/// "…が書きました:" style headers, "-----Original Message-----", Outlook `From:/Sent:` blocks,
/// and returns everything from the first such marker to the end as the quoted part. Returns
/// (text, None) if no quote is found.
pub fn split_quote(text: &str) -> (String, Option<String>) {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut start: Option<usize> = None;
    for i in 0..lines.len() {
        let l = lines[i];
        let found = if l.trim_start().starts_with('>') || is_separator_line(l) || is_attribution(l) {
            true
        } else if is_outlook_block(&lines, i) {
            true
        } else if !l.trim().is_empty() && !is_colon_end(l.trim()) && is_wrap_start(l) && i + 1 < lines.len() {
            // Attribution wrapped over two (or three) lines.
            let n1 = lines[i + 1].trim();
            let two = format!("{} {}", l.trim(), n1);
            if !n1.is_empty() && is_attribution(&two) {
                true
            } else if i + 2 < lines.len() && !n1.is_empty() && !lines[i + 2].trim().is_empty() {
                is_attribution(&format!("{two} {}", lines[i + 2].trim()))
            } else {
                false
            }
        } else {
            false
        };
        if found {
            start = Some(i);
            break;
        }
    }
    let Some(mut s) = start else {
        return (normalized.trim_end().to_string(), None);
    };
    // Include a preceding rule line (Outlook uses a line of underscores).
    if s > 0 && is_underscore_rule(lines[s - 1]) {
        s -= 1;
    }
    let main = lines[..s].join("\n").trim_end().to_string();
    let quoted = lines[s..].join("\n").trim_end().to_string();
    if quoted.is_empty() {
        (main, None)
    } else {
        (main, Some(quoted))
    }
}

// ---------------------------------------------------------------------------------------------
// HTML helpers
// ---------------------------------------------------------------------------------------------

/// Given lowercase html and the byte index of the `<tag` start, return the byte index just past
/// the matching `</tag>` (handles nesting). Returns len when unbalanced.
fn element_end(lower: &str, start: usize, tag: &str) -> usize {
    let open = format!("<{tag}");
    let close = format!("</{tag}");
    let bytes = lower.as_bytes();
    let mut depth = 0usize;
    let mut i = start;
    while i < lower.len() {
        let rest = &lower[i..];
        if rest.starts_with(&close) {
            depth = depth.saturating_sub(1);
            let end = rest.find('>').map(|p| i + p + 1).unwrap_or(lower.len());
            if depth == 0 {
                return end;
            }
            i = end;
        } else if rest.starts_with(&open)
            && bytes
                .get(i + open.len())
                .map_or(false, |b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            depth += 1;
            i += open.len();
        } else {
            i += rest.chars().next().map_or(1, |c| c.len_utf8());
        }
    }
    lower.len()
}

/// Remove Gmail's `<div class="gmail_quote">` / `<blockquote>` from HTML for the text fallback.
pub fn strip_html_quote(html: &str) -> String {
    let mut out = html.to_string();
    loop {
        let lower = out.to_ascii_lowercase();
        let mut hit: Option<(usize, &str)> = lower.find("<blockquote").map(|p| (p, "blockquote"));
        let mut from = 0;
        while let Some(p) = lower[from..].find("<div") {
            let p = from + p;
            let tag_end = lower[p..].find('>').map(|e| p + e).unwrap_or(lower.len());
            if lower[p..tag_end].contains("gmail_quote") {
                if hit.map_or(true, |(h, _)| p < h) {
                    hit = Some((p, "div"));
                }
                break;
            }
            from = p + 4;
        }
        match hit {
            Some((p, tag)) => {
                let end = element_end(&lower, p, tag);
                out.replace_range(p..end, "");
            }
            None => break,
        }
    }
    out
}

fn nbsp_to_space(c: char) -> char {
    if c == '\u{a0}' {
        ' '
    } else {
        c
    }
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let window_end = rest.char_indices().nth(12).map_or(rest.len(), |(i, _)| i);
        if let Some(semi) = rest[..window_end].find(';') {
            let ent = &rest[1..semi];
            let rep: Option<String> = match ent {
                "amp" => Some("&".into()),
                "lt" => Some("<".into()),
                "gt" => Some(">".into()),
                "quot" => Some("\"".into()),
                "apos" => Some("'".into()),
                "nbsp" => Some(" ".into()),
                "copy" => Some("©".into()),
                "reg" => Some("®".into()),
                "hellip" => Some("…".into()),
                "mdash" => Some("—".into()),
                "ndash" => Some("–".into()),
                "yen" => Some("¥".into()),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
                    .map(nbsp_to_space)
                    .map(String::from),
                _ if ent.starts_with('#') => ent[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(nbsp_to_space)
                    .map(String::from),
                _ => None,
            };
            if let Some(r) = rep {
                out.push_str(&r);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

/// Simple HTML → plain text converter (strip tags, block tags → newlines, decode entities,
/// collapse whitespace).
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < html.len() {
        if bytes[i] == b'<' {
            if lower[i..].starts_with("<!--") {
                i = lower[i..].find("-->").map(|p| i + p + 3).unwrap_or(html.len());
                continue;
            }
            let end = match lower[i..].find('>') {
                Some(p) => i + p + 1,
                None => {
                    out.push('<');
                    i += 1;
                    continue;
                }
            };
            let inner = lower[i + 1..end - 1].trim();
            let closing = inner.starts_with('/');
            let name: String = inner
                .trim_start_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            match name.as_str() {
                "script" | "style" | "head" | "title" if !closing => {
                    let close = format!("</{name}");
                    i = lower[end..].find(&close).map_or(html.len(), |p| {
                        let from = end + p;
                        lower[from..].find('>').map_or(html.len(), |q| from + q + 1)
                    });
                    continue;
                }
                "br" | "p" | "div" | "tr" | "table" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "h5"
                | "h6" | "blockquote" | "hr" | "pre" | "section" | "article" | "header" | "footer" => {
                    out.push('\n');
                }
                "li" => {
                    if !closing {
                        out.push_str("\n- ");
                    }
                }
                "td" | "th" => out.push(' '),
                _ => {}
            }
            i = end;
        } else {
            let next = html[i..].find('<').map_or(html.len(), |p| i + p);
            out.push_str(&html[i..next]);
            i = next;
        }
    }
    let decoded = decode_entities(&out);
    let mut result = String::new();
    let mut blanks = 0;
    for l in decoded.split('\n') {
        let collapsed = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            blanks += 1;
            continue;
        }
        if !result.is_empty() {
            result.push('\n');
            if blanks > 0 {
                result.push('\n');
            }
        }
        blanks = 0;
        result.push_str(&collapsed);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_quote() {
        let (m, q) = split_quote("hello\nworld\n");
        assert_eq!(m, "hello\nworld");
        assert!(q.is_none());
    }

    #[test]
    fn gmail_en() {
        let t = "Thanks!\n\nOn Wed, Apr 1, 2026 at 10:24 AM Foo Bar <a@b.com> wrote:\n> hi\n> there\n";
        let (m, q) = split_quote(t);
        assert_eq!(m, "Thanks!");
        assert!(q.unwrap().starts_with("On Wed"));
    }

    #[test]
    fn gmail_en_wrapped() {
        let t = "OK\n\nOn Wed, Apr 1, 2026 at 10:24 AM Foo Bar\n<a@b.com> wrote:\n\n> hi\n";
        let (m, q) = split_quote(t);
        assert_eq!(m, "OK");
        assert!(q.unwrap().contains("> hi"));
    }

    #[test]
    fn gmail_ja() {
        let t = "了解です。\n\n2026年4月1日(水) 10:24 山田太郎 <a@b.com>:\n> 明日はどうですか\n";
        let (m, q) = split_quote(t);
        assert_eq!(m, "了解です。");
        assert!(q.unwrap().starts_with("2026年4月1日"));
    }

    #[test]
    fn apple_mail_ja() {
        let t = "はい\n\n2026/04/01 10:24、山田太郎 <a@b.com> のメッセージ:\n\n本文\n";
        let (m, q) = split_quote(t);
        assert_eq!(m, "はい");
        assert!(q.unwrap().ends_with("本文"));
    }

    #[test]
    fn original_message() {
        let t = "Hi\r\n\r\n-----Original Message-----\r\nFrom: x\r\nSent: y\r\nbody";
        let (m, q) = split_quote(t);
        assert_eq!(m, "Hi");
        assert!(q.unwrap().starts_with("-----Original"));
        let (m, q) = split_quote("やあ\n----- 元のメッセージ -----\n本文");
        assert_eq!(m, "やあ");
        assert!(q.is_some());
    }

    #[test]
    fn outlook_block() {
        let t = "Sure.\n\n________________________________\nFrom: Foo <a@b.com>\nSent: Wednesday, April 1, 2026 10:24 AM\nTo: me\nSubject: Re: x\n\nbody";
        let (m, q) = split_quote(t);
        assert_eq!(m, "Sure.");
        assert!(q.unwrap().starts_with("______"));
        let t = "了解\n\n差出人: 山田 <a@b.com>\n送信日時: 2026年4月1日\n宛先: me\n件名: x\n";
        let (m, q) = split_quote(t);
        assert_eq!(m, "了解");
        assert!(q.is_some());
    }

    #[test]
    fn plain_from_line_is_not_quote() {
        let (m, q) = split_quote("From: me, with love\nbye");
        assert!(q.is_none());
        assert_eq!(m, "From: me, with love\nbye");
    }

    #[test]
    fn only_quote() {
        let (m, q) = split_quote("> a\n> b");
        assert_eq!(m, "");
        assert_eq!(q.unwrap(), "> a\n> b");
    }

    #[test]
    fn strip_quote_html() {
        let h = "<div>Hi</div><div class=\"gmail_quote\"><div class=\"gmail_attr\">On x wrote:</div><blockquote><div>old</div></blockquote></div><div>bye</div>";
        assert_eq!(strip_html_quote(h), "<div>Hi</div><div>bye</div>");
        assert_eq!(strip_html_quote("a<blockquote>x<blockquote>y</blockquote>z</blockquote>b"), "ab");
    }

    #[test]
    fn html_text() {
        let t = html_to_text("<html><head><style>p{}</style></head><body><p>Hello&nbsp;<b>World</b> &amp; &#12354;</p><br><ul><li>a</li><li>b</li></ul></body></html>");
        assert_eq!(t, "Hello World & あ\n\n- a\n- b");
    }
}
