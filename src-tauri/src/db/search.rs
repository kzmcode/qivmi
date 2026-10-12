//! Full-text search: FTS5 trigram for queries >= 3 chars (escaped, phrase query), LIKE fallback
//! for shorter queries; optional date range. Results newest first.
use super::Db;
use crate::error::Result;
use crate::models::{SearchHit, SearchQuery};

impl Db {
    pub fn search(&self, q: &SearchQuery) -> Result<Vec<SearchHit>> {
        let _ = q;
        todo!()
    }
}
