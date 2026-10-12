//! Full-text search: FTS5 trigram for queries >= 3 chars (escaped, phrase query), LIKE fallback
//! for shorter queries; optional date range. Results newest first.
use rusqlite::params;

use super::queries::like_escape;
use super::Db;
use crate::error::Result;
use crate::models::{SearchHit, SearchQuery};

const EXCERPT_LEN: usize = 80;

/// Escape as an FTS5 phrase: wrap in double quotes, doubling embedded quotes.
pub(crate) fn fts_phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

fn lc(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// ~80 chars of `source` around the first (case-insensitive) occurrence of `needle`.
pub(crate) fn make_excerpt(source: &str, needle: &str) -> String {
    let src: Vec<char> = source.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    let nd: Vec<char> = needle.chars().map(lc).collect();
    let pos = if nd.is_empty() || nd.len() > src.len() {
        None
    } else {
        (0..=src.len() - nd.len()).find(|&i| src[i..i + nd.len()].iter().zip(&nd).all(|(a, b)| lc(*a) == *b))
    };
    let start = pos.map(|p| p.saturating_sub(20)).unwrap_or(0);
    let end = (start + EXCERPT_LEN).min(src.len());
    let mut s: String = src[start..end].iter().collect();
    s = s.trim().to_string();
    if start > 0 {
        s.insert(0, '…');
    }
    if end < src.len() {
        s.push('…');
    }
    s
}

impl Db {
    pub fn search(&self, q: &SearchQuery) -> Result<Vec<SearchHit>> {
        let text = q.text.as_deref().map(str::trim).unwrap_or("");
        let limit = q.limit.unwrap_or(100).max(1);
        let nchars = text.chars().count();

        let mut sql = String::from(
            "SELECT m.id, m.conversation_id, c.peer_email, c.peer_name, m.subject, m.body_text, m.snippet, m.date, m.is_outgoing
             FROM messages m JOIN conversations c ON c.id = m.conversation_id ",
        );
        let mut where_ = String::from("WHERE m.account_id = ?1 AND (?2 IS NULL OR m.date >= ?2) AND (?3 IS NULL OR m.date < ?3) ");
        // ?4 is the text param (phrase or LIKE pattern) when present.
        let text_param: Option<String> = if nchars >= 3 {
            sql = sql.replace(
                "FROM messages m ",
                "FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid ",
            );
            where_.push_str("AND messages_fts MATCH ?4 ");
            Some(fts_phrase(text))
        } else if nchars >= 1 {
            where_.push_str(
                "AND (m.subject LIKE ?4 ESCAPE '\\' OR m.body_text LIKE ?4 ESCAPE '\\' OR m.from_name LIKE ?4 ESCAPE '\\' OR m.from_email LIKE ?4 ESCAPE '\\') ",
            );
            Some(format!("%{}%", like_escape(text)))
        } else {
            None
        };
        sql.push_str(&where_);
        sql.push_str("ORDER BY m.date DESC, m.id DESC LIMIT ?5");

        let c = self.r();
        let mut st = c.prepare(&sql)?;
        let rows: Vec<(SearchHit, Option<String>, Option<String>)> = {
            let map = |r: &rusqlite::Row| -> rusqlite::Result<(SearchHit, Option<String>, Option<String>)> {
                Ok((
                    SearchHit {
                        message_id: r.get(0)?,
                        conversation_id: r.get(1)?,
                        peer_email: r.get(2)?,
                        peer_name: r.get(3)?,
                        subject: r.get(4)?,
                        excerpt: String::new(),
                        date: r.get(7)?,
                        is_outgoing: r.get::<_, i64>(8)? != 0,
                    },
                    r.get(5)?,
                    r.get(6)?,
                ))
            };
            let it = st.query_map(params![q.account_id, q.date_from, q.date_to, text_param, limit], map)?;
            it.collect::<rusqlite::Result<Vec<_>>>()?
        };
        Ok(rows
            .into_iter()
            .map(|(mut hit, body, snippet)| {
                let source = body
                    .filter(|b| !b.is_empty())
                    .or_else(|| snippet.filter(|s| !s.is_empty()))
                    .or_else(|| hit.subject.clone())
                    .unwrap_or_default();
                hit.excerpt = make_excerpt(&source, text);
                hit
            })
            .collect())
    }
}
