//! multipart/mixed batch request builder and response parser for the Gmail batch endpoint.
use crate::error::{Error, Result};

pub const BATCH_URL: &str = "https://gmail.googleapis.com/batch/gmail/v1";

/// One sub-response of a batch call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPart {
    /// Index taken from `Content-ID: <response-N>`.
    pub index: usize,
    pub status: u16,
    pub body: String,
}

/// Build a multipart/mixed body; `paths[i]` is the relative request line target
/// (e.g. `/gmail/v1/users/me/messages/abc?format=full`). Returns (boundary, body).
pub fn build_batch_body(paths: &[String]) -> (String, String) {
    build_batch_body_with_method("GET", paths)
}

/// Like [`build_batch_body`] with another method. Sub-requests carry no body (e.g. `POST .../trash`).
pub fn build_batch_body_with_method(method: &str, paths: &[String]) -> (String, String) {
    let boundary = format!("qivmi_batch_{}", crate::auth::oauth::random_urlsafe(12).replace(['-', '_'], "x"));
    let extra = if method == "GET" { "" } else { "Content-Length: 0\r\n" };
    let mut body = String::new();
    for (i, p) in paths.iter().enumerate() {
        body.push_str(&format!(
            "--{boundary}\r\nContent-Type: application/http\r\nContent-ID: <{i}>\r\n\r\n{method} {p}\r\n{extra}\r\n"
        ));
    }
    body.push_str(&format!("--{boundary}--\r\n"));
    (boundary, body)
}

pub fn boundary_from_content_type(ct: &str) -> Option<String> {
    let lower = ct.to_ascii_lowercase();
    let pos = lower.find("boundary=")?;
    let rest = &ct[pos + "boundary=".len()..];
    let rest = rest.trim_start();
    if let Some(r) = rest.strip_prefix('"') {
        r.split('"').next().map(|s| s.to_string())
    } else {
        Some(rest.split([';', ' ']).next().unwrap_or("").to_string())
    }
    .filter(|s| !s.is_empty())
}

/// Split at the first blank line (CRLF or LF). Returns (head, rest).
fn split_head(s: &str) -> (&str, &str) {
    let a = s.find("\r\n\r\n").map(|i| (i, 4));
    let b = s.find("\n\n").map(|i| (i, 2));
    let pick = match (a, b) {
        (Some(x), Some(y)) => Some(if x.0 <= y.0 { x } else { y }),
        (x, y) => x.or(y),
    };
    match pick {
        Some((i, l)) => (&s[..i], &s[i + l..]),
        None => (s, ""),
    }
}

pub fn parse_batch_response(content_type: &str, body: &str) -> Result<Vec<BatchPart>> {
    let boundary = boundary_from_content_type(content_type)
        .ok_or_else(|| Error::Other("バッチ応答の boundary を取得できませんでした".into()))?;
    let delim = format!("--{boundary}");
    let mut out = Vec::new();
    for (n, chunk) in body.split(&delim).enumerate() {
        if n == 0 {
            continue; // preamble
        }
        if chunk.starts_with("--") {
            break; // closing delimiter
        }
        let chunk = chunk.trim_start_matches(['\r', '\n']);
        if chunk.trim().is_empty() {
            continue;
        }
        // Part headers, then the embedded HTTP response.
        let (part_headers, inner) = split_head(chunk);
        let index = part_headers
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim().eq_ignore_ascii_case("content-id").then(|| v.trim().to_string())
            })
            .and_then(|v| {
                let v = v.trim_matches(['<', '>']);
                v.rsplit(['-', '_']).next().and_then(|d| d.parse::<usize>().ok())
            })
            .unwrap_or(n - 1);
        let (inner_head, inner_body) = split_head(inner);
        let status_line = inner_head.lines().next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| Error::Other(format!("バッチ応答のステータス行が不正です: {status_line}")))?;
        out.push(BatchPart { index, status, body: inner_body.trim().to_string() });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "--batch_AbCdEf123\r\n\
Content-Type: application/http\r\n\
Content-ID: <response-0>\r\n\
\r\n\
HTTP/1.1 200 OK\r\n\
Content-Type: application/json; charset=UTF-8\r\n\
Vary: Origin\r\n\
Content-Length: 61\r\n\
\r\n\
{\r\n  \"id\": \"18c1\",\r\n  \"threadId\": \"18c0\",\r\n  \"snippet\": \"hi\"\r\n}\r\n\
\r\n\
--batch_AbCdEf123\r\n\
Content-Type: application/http\r\n\
Content-ID: <response-1>\r\n\
\r\n\
HTTP/1.1 404 Not Found\r\n\
Content-Type: application/json; charset=UTF-8\r\n\
\r\n\
{\"error\":{\"code\":404,\"message\":\"Requested entity was not found.\",\"errors\":[{\"reason\":\"notFound\"}]}}\r\n\
\r\n\
--batch_AbCdEf123\r\n\
Content-Type: application/http\r\n\
Content-ID: <response-2>\r\n\
\r\n\
HTTP/1.1 429 Too Many Requests\r\n\
Content-Type: application/json\r\n\
\r\n\
{\"error\":{\"code\":429,\"message\":\"Too many\"}}\r\n\
--batch_AbCdEf123--\r\n";

    #[test]
    fn parses_realistic_response() {
        let parts = parse_batch_response("multipart/mixed; boundary=batch_AbCdEf123", SAMPLE).unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!((parts[0].index, parts[0].status), (0, 200));
        let v: serde_json::Value = serde_json::from_str(&parts[0].body).unwrap();
        assert_eq!(v["id"], "18c1");
        assert_eq!((parts[1].index, parts[1].status), (1, 404));
        assert!(parts[1].body.contains("notFound"));
        assert_eq!((parts[2].index, parts[2].status), (2, 429));
    }

    #[test]
    fn boundary_quoted_and_trailing() {
        assert_eq!(boundary_from_content_type("multipart/mixed; boundary=\"abc\"; x=y").as_deref(), Some("abc"));
        assert_eq!(boundary_from_content_type("multipart/mixed; boundary=abc; x=y").as_deref(), Some("abc"));
        assert_eq!(boundary_from_content_type("text/plain"), None);
    }

    #[test]
    fn builds_request() {
        let (b, body) = build_batch_body(&["/gmail/v1/users/me/messages/a?format=full".into(), "/x".into()]);
        assert!(body.contains(&format!("--{b}\r\nContent-Type: application/http\r\nContent-ID: <1>\r\n\r\nGET /x\r\n\r\n")));
        assert!(body.ends_with(&format!("--{b}--\r\n")));
    }
}
