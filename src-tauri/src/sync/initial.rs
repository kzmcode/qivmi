//! Initial sync (requirements 5.5.1).
use std::collections::HashSet;

use super::{to_new_message, SyncManager};
use crate::db::NewMessage;
use crate::error::{Error, Result};
use crate::gmail::types::MessageFormat;
use crate::models::SyncPhase;

const READY_AT: i64 = 500;
const EMIT_EVERY: usize = 2000;

impl SyncManager {
    /// Resumable: ids already stored are skipped; the historyId saved on the first attempt is kept
    /// (an older start point is always safe).
    pub(super) async fn initial_sync(&self, account_id: &str, self_email: &str) -> Result<()> {
        let client = self.client(account_id);
        let acct = self
            .db
            .get_account(account_id)?
            .ok_or_else(|| Error::NotFound(format!("account {account_id}")))?;
        if acct.history_id.is_none() {
            let p = self.track(client.get_profile().await)?;
            self.db.set_history_id(account_id, &p.history_id)?;
        }

        self.update_status(account_id, |s| {
            s.phase = SyncPhase::Listing;
            s.fetched = 0;
            s.total = 0;
            s.ready = false;
            s.message = None;
        });
        let mut ids: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let r = self.track(client.list_messages("newer_than:1y", token.as_deref(), 500).await)?;
            ids.extend(r.messages.into_iter().map(|m| m.id));
            let n = ids.len() as i64;
            self.update_status(account_id, |s| s.fetched = n);
            token = r.next_page_token;
            if token.is_none() {
                break;
            }
        }

        let mut existing: HashSet<String> = HashSet::new();
        for chunk in ids.chunks(500) {
            existing.extend(self.db.existing_gmail_ids(account_id, chunk)?);
        }
        let todo: Vec<String> = ids.iter().filter(|i| !existing.contains(*i)).cloned().collect();
        let total = ids.len() as i64;
        let mut fetched = total - todo.len() as i64;
        let mut stored = self.db.count_messages(account_id)?;
        let mut ready = stored >= READY_AT;
        let mut since_emit = 0usize;
        self.update_status(account_id, |s| {
            s.phase = SyncPhase::Metadata;
            s.fetched = fetched;
            s.total = total;
            s.ready = ready;
        });
        if ready {
            self.emit_conversations_changed(account_id);
        }

        for chunk in todo.chunks(50) {
            let msgs = self.track(client.get_messages_batch(chunk, MessageFormat::Metadata).await)?;
            let nms: Vec<NewMessage> = msgs
                .iter()
                .filter_map(|m| to_new_message(account_id, &crate::mime::parse_metadata(m, self_email)))
                .collect();
            if !nms.is_empty() {
                self.db.upsert_messages(&nms)?;
            }
            fetched += chunk.len() as i64;
            stored += nms.len() as i64;
            since_emit += nms.len();
            let mut emit = false;
            if !ready && stored >= READY_AT {
                ready = true;
                emit = true;
            } else if since_emit >= EMIT_EVERY {
                emit = true;
            }
            if emit {
                since_emit = 0;
                self.emit_conversations_changed(account_id);
                self.refresh_badge();
            }
            self.update_status(account_id, |s| {
                s.fetched = fetched;
                s.ready = ready;
            });
        }

        self.db.set_initial_sync_done(account_id, true)?;
        self.update_status(account_id, |s| {
            s.phase = SyncPhase::Idle;
            s.fetched = total;
            s.total = total;
            s.ready = true;
            s.message = None;
        });
        self.emit_conversations_changed(account_id);
        self.refresh_badge();
        Ok(())
    }
}
