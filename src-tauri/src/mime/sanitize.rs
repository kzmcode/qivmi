//! HTML sanitization (ammonia) and remote resource blocking.
use std::borrow::Cow;
use std::collections::HashMap;

fn style_is_dangerous(value: &str) -> bool {
    let l = value.to_ascii_lowercase();
    l.contains("expression(")
        || l.contains("javascript:")
        || l.contains("vbscript:")
        || l.contains("@import")
        || l.contains("behavior:")
        || l.contains("-moz-binding")
        || l.contains('\\')
        || l.contains("/*")
}

fn url_scheme(value: &str) -> Option<String> {
    let v: String = value
        .trim()
        .chars()
        .filter(|c| !c.is_ascii_control() && !c.is_whitespace())
        .collect();
    let idx = v.find(':')?;
    let scheme = &v[..idx];
    if scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.') {
        Some(scheme.to_ascii_lowercase())
    } else {
        None
    }
}

fn img_src_ok(value: &str) -> bool {
    let compact: String = value.trim().chars().filter(|c| !c.is_whitespace()).collect();
    match url_scheme(value).as_deref() {
        None => true, // relative or protocol-relative
        Some("http") | Some("https") | Some("cid") => true,
        Some("data") => compact.to_ascii_lowercase().starts_with("data:image/"),
        _ => false,
    }
}

/// Collect the contents of `<style>` blocks (ammonia drops them) as one sanitized stylesheet.
/// The viewer's CSP still blocks every network load (`@import`, remote `url()`, fonts), so this
/// only has to keep the CSS from breaking out of its `<style>` element or using legacy
/// script-capable constructs.
fn extract_styles(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut css = String::new();
    let mut from = 0;
    while let Some(p) = lower[from..].find("<style") {
        let open = from + p;
        let Some(gt) = lower[open..].find('>') else { break };
        let start = open + gt + 1;
        let end = lower[start..].find("</style").map_or(html.len(), |e| start + e);
        css.push_str(&html[start..end]);
        css.push('\n');
        from = end;
    }
    sanitize_css(&css)
}

fn sanitize_css(css: &str) -> String {
    // No '<' at all: it cannot close the <style> element or open a tag. No backslash escapes,
    // which could spell the blocked keywords below.
    let cleaned: String = css.chars().filter(|&c| c != '<' && c != '\\').collect();
    let bad = ["expression(", "javascript:", "vbscript:", "behavior:", "-moz-binding", "@import"];
    // Drop whole rules (text up to the next '}' or ';' at top level) containing a bad construct.
    let mut out = String::with_capacity(cleaned.len());
    for chunk in cleaned.split_inclusive(['}', ';']) {
        let l = chunk.to_ascii_lowercase();
        if !bad.iter().any(|b| l.contains(b)) {
            out.push_str(chunk);
        } else if chunk.ends_with('}') && !chunk.contains('{') {
            // Dropped the last declaration of a rule: keep the rule closed.
            out.push('}');
        }
    }
    out.trim().to_string()
}

/// Sanitize untrusted email HTML with ammonia: no scripts, event handlers, forms, iframes,
/// objects; keep inline styles and tables; links get target=_blank rel=noopener noreferrer.
/// `cid:` image sources are kept (resolved at display time).
///
/// Notes: `<style>` blocks are kept after `sanitize_css`; inline `style` attributes containing
/// `expression(`, `javascript:`, `@import`, `behavior:`, backslash escapes or comments are removed
/// entirely. External loads from CSS (`url(...)`) are blocked by the iframe CSP, not here.
pub fn sanitize_html(html: &str) -> String {
    let mut b = ammonia::Builder::default();
    b.add_tags(["font", "big", "center", "caption", "colgroup", "col", "tfoot"]);
    b.add_generic_attributes([
        "style", "class", "align", "valign", "bgcolor", "width", "height", "dir", "lang", "title",
    ]);
    b.add_tag_attributes("img", ["src", "srcset", "alt", "width", "height"]);
    b.add_tag_attributes("font", ["color", "face", "size"]);
    b.add_tag_attributes("table", ["border", "cellpadding", "cellspacing", "background"]);
    b.add_tag_attributes("td", ["background", "colspan", "rowspan", "nowrap"]);
    b.add_tag_attributes("th", ["background", "colspan", "rowspan", "nowrap"]);
    b.add_tag_attributes("col", ["span"]);
    b.add_tag_attributes("colgroup", ["span"]);
    b.add_url_schemes(["cid", "data"]);
    b.link_rel(Some("noopener noreferrer"));
    let mut attrs: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
    attrs.insert("a", HashMap::from([("target", "_blank")]));
    b.set_tag_attribute_values(attrs);
    b.attribute_filter(|element, attribute, value| -> Option<Cow<str>> {
        match attribute {
            "style" => {
                if style_is_dangerous(value) {
                    None
                } else {
                    Some(Cow::Borrowed(value))
                }
            }
            "href" => match url_scheme(value).as_deref() {
                None | Some("http") | Some("https") | Some("mailto") | Some("tel") => Some(Cow::Borrowed(value)),
                _ => None,
            },
            "src" if element == "img" => img_src_ok(value).then(|| Cow::Borrowed(value)),
            "src" => None,
            "srcset" => {
                let l = value.to_ascii_lowercase();
                if l.contains("javascript:") || l.contains("data:text") {
                    None
                } else {
                    Some(Cow::Borrowed(value))
                }
            }
            "background" => match url_scheme(value).as_deref() {
                None | Some("http") | Some("https") | Some("cid") => Some(Cow::Borrowed(value)),
                _ => None,
            },
            _ => Some(Cow::Borrowed(value)),
        }
    });
    let body = b.clean(html).to_string();
    let css = extract_styles(html);
    if css.is_empty() {
        body
    } else {
        format!("<style>{css}</style>{body}")
    }
}

fn is_remote_url(v: &str) -> bool {
    let t = v.trim().to_ascii_lowercase();
    t.starts_with("http://") || t.starts_with("https://") || t.starts_with("//")
}

/// Replace `url(<remote>)` occurrences in a CSS string with `url()`. Returns (new, count).
fn block_css_urls(css: &str) -> (String, usize) {
    let lower = css.to_ascii_lowercase();
    let mut out = String::with_capacity(css.len());
    let mut count = 0;
    let mut i = 0;
    while let Some(p) = lower[i..].find("url(") {
        let start = i + p;
        let inner_start = start + 4;
        let Some(close) = lower[inner_start..].find(')') else { break };
        let inner = &css[inner_start..inner_start + close];
        let cleaned = inner
            .replace("&quot;", "")
            .replace("&#39;", "")
            .replace(['"', '\''], "");
        out.push_str(&css[i..start]);
        if is_remote_url(&cleaned) {
            out.push_str("url()");
            count += 1;
        } else {
            out.push_str(&css[start..inner_start + close + 1]);
        }
        i = inner_start + close + 1;
    }
    out.push_str(&css[i..]);
    (out, count)
}

/// Rewrite remote (http/https) resources in already-sanitized HTML so they don't load
/// (img src, srcset, background, CSS url()). Returns (html, blocked_count).
///
/// Blocked attributes are renamed to `data-qivmi-blocked-<name>` (e.g. `data-qivmi-blocked-src`)
/// so the frontend can restore them when the user allows remote images.
pub fn block_remote_resources(html: &str) -> (String, usize) {
    let mut out = String::with_capacity(html.len() + 64);
    let mut count = 0usize;
    let bytes = html.as_bytes();
    let mut i = 0;
    while i < html.len() {
        if bytes[i] != b'<' {
            let next = html[i..].find('<').map_or(html.len(), |p| i + p);
            out.push_str(&html[i..next]);
            i = next;
            continue;
        }
        let next = bytes.get(i + 1).copied().unwrap_or(b' ');
        if !(next.is_ascii_alphabetic()) {
            // closing tag, comment or stray: copy through to '>'
            let end = html[i..].find('>').map_or(html.len(), |p| i + p + 1);
            out.push_str(&html[i..end]);
            i = end;
            continue;
        }
        // Start tag: parse name and attributes.
        let mut j = i + 1;
        while j < html.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' && bytes[j] != b'/' {
            j += 1;
        }
        out.push_str(&html[i..j]);
        loop {
            // whitespace
            let ws_start = j;
            while j < html.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            out.push_str(&html[ws_start..j]);
            if j >= html.len() {
                break;
            }
            if bytes[j] == b'>' {
                out.push('>');
                j += 1;
                break;
            }
            if bytes[j] == b'/' {
                out.push('/');
                j += 1;
                continue;
            }
            let ns = j;
            while j < html.len() && !bytes[j].is_ascii_whitespace() && !matches!(bytes[j], b'=' | b'>' | b'/') {
                j += 1;
            }
            let name = &html[ns..j];
            let mut value: Option<&str> = None;
            let mut quote = '"';
            if j < html.len() && bytes[j] == b'=' {
                j += 1;
                if j < html.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    quote = bytes[j] as char;
                    let vs = j + 1;
                    let ve = html[vs..].find(quote).map_or(html.len(), |p| vs + p);
                    value = Some(&html[vs..ve]);
                    j = (ve + 1).min(html.len());
                } else {
                    let vs = j;
                    while j < html.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                        j += 1;
                    }
                    value = Some(&html[vs..j]);
                }
            }
            let lname = name.to_ascii_lowercase();
            match (lname.as_str(), value) {
                ("src" | "background", Some(v)) if is_remote_url(&decode_attr(v)) => {
                    count += 1;
                    out.push_str(&format!("data-qivmi-blocked-{lname}={quote}{v}{quote}"));
                }
                ("srcset", Some(v)) if v.to_ascii_lowercase().contains("http") || v.contains("//") => {
                    count += 1;
                    out.push_str(&format!("data-qivmi-blocked-srcset={quote}{v}{quote}"));
                }
                ("style", Some(v)) => {
                    let (nv, n) = block_css_urls(v);
                    count += n;
                    out.push_str(&format!("{name}={quote}{nv}{quote}"));
                }
                (_, Some(v)) => out.push_str(&format!("{name}={quote}{v}{quote}")),
                (_, None) => out.push_str(name),
            }
        }
        i = j;
    }
    (out, count)
}

fn decode_attr(v: &str) -> String {
    v.replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_dangerous() {
        let h = r#"<p onclick="x()" style="color:red">Hi<script>alert(1)</script><iframe src="http://x"></iframe><form action="/"><input></form><object data="x"></object><meta http-equiv="refresh" content="0"></p><a href="javascript:alert(1)">x</a><a href="https://e.com/">y</a>"#;
        let s = sanitize_html(h);
        assert!(!s.contains("script"), "{s}");
        assert!(!s.contains("onclick"));
        assert!(!s.contains("iframe"));
        assert!(!s.contains("<form"));
        assert!(!s.contains("<input"));
        assert!(!s.contains("<object"));
        assert!(!s.contains("<meta"));
        assert!(!s.contains("javascript:"));
        assert!(s.contains(r#"style="color:red""#));
        assert!(s.contains(r#"target="_blank""#), "{s}");
        assert!(s.contains("noopener noreferrer"));
    }

    #[test]
    fn style_filter() {
        let s = sanitize_html(r#"<div style="width:expression(alert(1))">a</div><div style="background:url(javascript:x)">b</div><div style="color:blue">c</div>"#);
        assert!(!s.contains("expression"));
        assert!(!s.contains("javascript"));
        assert!(s.contains("color:blue"));
    }

    #[test]
    fn keeps_tables_and_images() {
        let s = sanitize_html(
            r##"<table width="100%" bgcolor="#fff"><tr><td colspan="2" align="center" style="padding:4px"><img src="cid:abc" alt="a" width="10"><img src="data:image/png;base64,AAAA"><img src="https://e.com/a.png" srcset="https://e.com/a2.png 2x"><img src="data:text/html;base64,AAA"></td></tr></table>"##,
        );
        assert!(s.contains("<table"));
        assert!(s.contains(r#"src="cid:abc""#), "{s}");
        assert!(s.contains("data:image/png"));
        assert!(s.contains("https://e.com/a.png"));
        assert!(s.contains("srcset"));
        assert!(!s.contains("data:text/html"));
        assert!(s.contains("colspan"));
    }

    #[test]
    fn blocks_remote() {
        let h = r#"<div style="background:url('https://e.com/b.png');color:red"><img src="https://e.com/a.png" srcset="https://e.com/a2.png 2x" alt="x"><img src="cid:1"><table background="http://e.com/t.png"></table><a href="https://e.com">l</a></div>"#;
        let (o, n) = block_remote_resources(h);
        assert_eq!(n, 4, "{o}");
        assert!(o.contains("data-qivmi-blocked-src=\"https://e.com/a.png\""));
        assert!(o.contains("data-qivmi-blocked-srcset"));
        assert!(o.contains("data-qivmi-blocked-background"));
        assert!(o.contains("url();color:red"));
        assert!(o.contains(r#"src="cid:1""#));
        assert!(o.contains(r#"href="https://e.com""#));
        assert!(!o.contains(" src=\"https"));
    }

    #[test]
    fn keeps_sanitized_style_blocks() {
        let s = sanitize_html(
            "<style>.btn{color:red} @import url(https://e.com/x.css); p{margin:0}</style><style>td{x:expression(alert(1))}</style><p class=btn>a</p>",
        );
        assert!(s.starts_with("<style>"), "{s}");
        assert!(s.contains(".btn{color:red}"));
        assert!(!s.contains("@import"));
        assert!(!s.contains("expression"));
        let s = sanitize_html("<style>td{a:1;b:expression(x)} p{c:2}</style>x");
        assert!(s.contains("td{a:1;} p{c:2}"), "{s}");
        // A stylesheet cannot close its own element.
        let s = sanitize_html("<style>p{}</style><script>alert(1)</script></style><p>x</p>");
        assert!(!s.contains("<script"), "{s}");
        let s = sanitize_html("<style>a{content:\"</style><script>alert(1)</script>\"}</style>");
        assert!(!s.contains("<script"), "{s}");
    }

    #[test]
    fn block_after_sanitize_roundtrip() {
        let s = sanitize_html(r#"<p>a &lt; b</p><img src="https://x.com/i.gif">"#);
        let (o, n) = block_remote_resources(&s);
        assert_eq!(n, 1);
        assert!(o.contains("a &lt; b"));
    }
}
