//! Body fetch worker: prioritized conversations first, then idle background newest-first.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use super::SyncManager;
use crate::db::NewAttachment;
use crate::error::{Error, Result};
use crate::gmail::types::MessageFormat;
use crate::models::SyncPhase;

const BATCH: i64 = 50;
/// Pause between background batches so interactive requests keep headroom in the shared limiter.
const BACKGROUND_PAUSE: Duration = Duration::from_millis(1500);
const IDLE_WAIT: Duration = Duration::from_secs(30);

impl SyncManager {
    pub(super) async fn body_task(self: Arc<Self>, account_id: String) {
        let rt = self.rt(&account_id);
        let mut skip: HashSet<String> = HashSet::new();
        let mut done_count: i64 = 0;
        loop {
            if self.is_stopped(&account_id) {
                return;
            }
            let prio = rt.priority.lock().unwrap().pop_front();
            let initial_done = self.db.get_account(&account_id).ok().flatten().map_or(false, |a| a.initial_sync_done);
            if prio.is_none() && !initial_done {
                wait(&rt, Duration::from_secs(5)).await;
                continue;
            }
            let limit = BATCH + skip.len() as i64;
            let rows = match self.db.messages_needing_body(&account_id, prio, limit) {
                Ok(r) => r.into_iter().filter(|(_, g)| !skip.contains(g)).take(BATCH as usize).collect::<Vec<_>>(),
                Err(e) => {
                    log::warn!("messages_needing_body: {e}");
                    wait(&rt, IDLE_WAIT).await;
                    continue;
                }
            };
            if rows.is_empty() {
                if prio.is_some() {
                    continue;
                }
                if done_count > 0 {
                    done_count = 0;
                    self.update_status(&account_id, |s| {
                        if s.phase == SyncPhase::Bodies {
                            s.phase = SyncPhase::Idle;
                        }
                    });
                }
                skip.clear();
                wait(&rt, IDLE_WAIT).await;
                continue;
            }
            match self.fetch_bodies(&account_id, &rows).await {
                Ok(stored) => {
                    let stored_set: HashSet<&String> = stored.iter().collect();
                    for (_, g) in &rows {
                        if !stored_set.contains(g) {
                            skip.insert(g.clone());
                        }
                    }
                    done_count += stored.len() as i64;
                    if rows.len() as i64 == BATCH {
                        if let Some(c) = prio {
                            rt.priority.lock().unwrap().push_front(c);
                        }
                    }
                    let n = done_count;
                    self.update_status(&account_id, |s| {
                        if matches!(s.phase, SyncPhase::Idle | SyncPhase::Bodies) {
                            s.phase = SyncPhase::Bodies;
                            s.fetched = n;
                            s.total = n + BATCH;
                        }
                    });
                    if prio.is_none() {
                        tokio::time::sleep(BACKGROUND_PAUSE).await;
                    }
                }
                Err(Error::NeedsReauth(_)) => {
                    self.handle_reauth(&account_id);
                    return;
                }
                Err(e) => {
                    log::warn!("body fetch failed for {account_id}: {e}");
                    if let Some(c) = prio {
                        rt.priority.lock().unwrap().push_back(c);
                    }
                    wait(&rt, Duration::from_secs(15)).await;
                }
            }
        }
    }

    /// Fetch + store bodies for `rows` (local id, gmail id). Returns gmail ids stored.
    async fn fetch_bodies(&self, account_id: &str, rows: &[(i64, String)]) -> Result<Vec<String>> {
        let client = self.client(account_id);
        let ids: Vec<String> = rows.iter().map(|(_, g)| g.clone()).collect();
        let local: HashMap<&str, i64> = rows.iter().map(|(l, g)| (g.as_str(), *l)).collect();
        let msgs = self.track(client.get_messages_batch(&ids, MessageFormat::Full).await)?;
        let mut stored = Vec::new();
        let mut by_conv: HashMap<i64, Vec<i64>> = HashMap::new();
        for m in &msgs {
            let Some(&lid) = local.get(m.id.as_str()) else { continue };
            let body = crate::mime::parse_full(m);
            let atts: Vec<NewAttachment> = body
                .attachments
                .iter()
                .map(|a| NewAttachment {
                    gmail_attachment_id: a.gmail_attachment_id.clone(),
                    filename: a.filename.clone(),
                    mime_type: a.mime_type.clone(),
                    size: a.size,
                    content_id: a.content_id.clone(),
                })
                .collect();
            self.db.set_message_body(
                lid,
                &body.body_text,
                body.quoted_text.as_deref(),
                body.html_sanitized.as_deref(),
                body.html_only,
                &atts,
            )?;
            stored.push(m.id.clone());
            if let Some(row) = self.db.get_message(lid)? {
                by_conv.entry(row.conversation_id).or_default().push(lid);
            }
        }
        for (cid, mids) in by_conv {
            self.emit_messages_changed(cid, mids);
        }
        Ok(stored)
    }
}

/// Wait for a wake-up (priority queued) or the timeout.
async fn wait(rt: &super::AccountRt, d: Duration) {
    tokio::select! {
        _ = rt.body_notify.notified() => {}
        _ = tokio::time::sleep(d) => {}
    }
}
