//! Differential sync via history.list (requirements 5.5.2) and the 404 fallback.
use std::collections::{HashMap, HashSet};

use super::{is_notifiable, is_trashed, now_ms, to_new_message, SyncManager};
use crate::db::{AccountRow, NewMessage};
use crate::error::{Error, Result};
use crate::gmail::types::MessageFormat;

/// At most this many individual notifications per poll, otherwise one summary.
const MAX_INDIVIDUAL_NOTIFICATIONS: usize = 3;
const DAY_MS: i64 = 86_400_000;

struct Notif {
    conversation_id: i64,
    title: String,
    subject: String,
    snippet: String,
}

impl SyncManager {
    pub(super) async fn poll_account(&self, account_id: &str) -> Result<()> {
        let acct = self
            .db
            .get_account(account_id)?
            .ok_or_else(|| Error::NotFound(format!("account {account_id}")))?;
        let Some(start) = acct.history_id.clone() else {
            let p = self.track(self.client(account_id).get_profile().await)?;
            self.db.set_history_id(account_id, &p.history_id)?;
            return Ok(());
        };
        match self.diff_sync(&acct, &start).await {
            Err(Error::HistoryExpired) => {
                log::warn!("history expired for {account_id}, resyncing last 7 days");
                self.resync_recent(&acct).await
            }
            r => r,
        }
    }

    async fn diff_sync(&self, acct: &AccountRow, start: &str) -> Result<()> {
        let account_id = acct.id.as_str();
        let self_email = crate::mime::normalize_address(&acct.email);
        let client = self.client(account_id);

        let mut added: Vec<String> = Vec::new();
        let mut added_seen: HashSet<String> = HashSet::new();
        let mut deleted: Vec<String> = Vec::new();
        let mut labels: HashMap<String, Vec<String>> = HashMap::new();
        let mut last_history: Option<String> = None;
        let mut token: Option<String> = None;
        loop {
            let r = self.track(client.list_history(start, token.as_deref()).await)?;
            for rec in &r.history {
                for a in &rec.messages_added {
                    if added_seen.insert(a.message.id.clone()) {
                        added.push(a.message.id.clone());
                    }
                }
                for d in &rec.messages_deleted {
                    deleted.push(d.message.id.clone());
                }
                for l in rec.labels_added.iter().chain(rec.labels_removed.iter()) {
                    labels.insert(l.message.id.clone(), l.message.label_ids.clone());
                }
            }
            if r.history_id.is_some() {
                last_history = r.history_id;
            }
            token = r.next_page_token;
            if token.is_none() {
                break;
            }
        }

        let deleted_set: HashSet<&String> = deleted.iter().collect();
        added.retain(|i| !deleted_set.contains(i));
        let existing: HashSet<String> = self.db.existing_gmail_ids(account_id, &added)?.into_iter().collect();
        let unknown: Vec<String> = added.into_iter().filter(|i| !existing.contains(i)).collect();

        let mut new_ids: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut reload: HashSet<i64> = HashSet::new();
        let mut notifs: Vec<Notif> = Vec::new();

        if !unknown.is_empty() {
            let msgs = self.track(client.get_messages_batch(&unknown, MessageFormat::Metadata).await)?;
            let nms: Vec<NewMessage> = msgs
                .iter()
                .filter_map(|m| to_new_message(account_id, &crate::mime::parse_metadata(m, &self_email)))
                .collect();
            let res = self.db.upsert_messages(&nms)?;
            let hidden = self.db.get_settings().map(|s| s.hidden_categories).unwrap_or_default();
            for (nm, (mid, cid, inserted)) in nms.iter().zip(res.iter()) {
                if !*inserted {
                    continue;
                }
                new_ids.entry(*cid).or_default().push(*mid);
                if is_notifiable(nm, &hidden) {
                    let muted = self.db.get_conversation(*cid)?.map_or(false, |c| c.is_muted);
                    if !muted {
                        notifs.push(Notif {
                            conversation_id: *cid,
                            title: nm.peer_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| nm.peer_email.clone()),
                            subject: nm.subject.clone().unwrap_or_default(),
                            snippet: nm.snippet.clone().unwrap_or_default(),
                        });
                    }
                }
            }
        }

        let fresh: HashSet<&String> = unknown.iter().collect();
        for (gid, label_ids) in &labels {
            if fresh.contains(gid) || deleted_set.contains(gid) {
                continue;
            }
            let changed = if is_trashed(label_ids) {
                self.db.delete_message(account_id, gid)?
            } else {
                self.db.update_labels(account_id, gid, label_ids)?
            };
            if let Some(cid) = changed {
                reload.insert(cid);
            }
        }
        for gid in &deleted {
            if let Some(cid) = self.db.delete_message(account_id, gid)? {
                reload.insert(cid);
            }
        }

        if let Some(h) = last_history {
            self.db.set_history_id(account_id, &h)?;
        }

        let changed = !new_ids.is_empty() || !reload.is_empty();
        for cid in new_ids.keys() {
            self.queue_priority(account_id, *cid);
        }
        if changed {
            self.emit_conversations_changed(account_id);
            let convs: HashSet<i64> = new_ids.keys().copied().chain(reload.iter().copied()).collect();
            for cid in convs {
                let ids = if reload.contains(&cid) { Vec::new() } else { new_ids.remove(&cid).unwrap_or_default() };
                self.emit_messages_changed(cid, ids);
            }
            self.refresh_badge();
        }
        self.send_notifications(account_id, notifs);
        Ok(())
    }

    fn send_notifications(&self, account_id: &str, notifs: Vec<Notif>) {
        if notifs.is_empty() {
            return;
        }
        let enabled = self.db.get_settings().map(|s| s.notifications_enabled).unwrap_or(true);
        if !enabled {
            return;
        }
        if notifs.len() <= MAX_INDIVIDUAL_NOTIFICATIONS {
            for n in &notifs {
                crate::notify::notify_new_mail(&self.app, account_id, n.conversation_id, &n.title, &n.subject, &n.snippet);
            }
        } else {
            let first = &notifs[0];
            crate::notify::notify_new_mail(
                &self.app,
                account_id,
                first.conversation_id,
                "Qivmi",
                &format!("新着メール {} 件", notifs.len()),
                "",
            );
        }
    }

    /// 404 fallback: reconcile the last 7 days against the server, then take a fresh historyId.
    async fn resync_recent(&self, acct: &AccountRow) -> Result<()> {
        let account_id = acct.id.as_str();
        let self_email = crate::mime::normalize_address(&acct.email);
        let client = self.client(account_id);
        // Take the historyId first so nothing arriving during the resync is missed.
        let profile = self.track(client.get_profile().await)?;

        let mut remote: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let r = self.track(client.list_messages("newer_than:7d", token.as_deref(), 500).await)?;
            remote.extend(r.messages.into_iter().map(|m| m.id));
            token = r.next_page_token;
            if token.is_none() {
                break;
            }
        }
        let mut existing: HashSet<String> = HashSet::new();
        for chunk in remote.chunks(500) {
            existing.extend(self.db.existing_gmail_ids(account_id, chunk)?);
        }
        let (known, unknown): (Vec<String>, Vec<String>) = remote.iter().cloned().partition(|i| existing.contains(i));

        let mut touched: HashSet<i64> = HashSet::new();
        if !unknown.is_empty() {
            let msgs = self.track(client.get_messages_batch(&unknown, MessageFormat::Metadata).await)?;
            let nms: Vec<NewMessage> = msgs
                .iter()
                .filter_map(|m| to_new_message(account_id, &crate::mime::parse_metadata(m, &self_email)))
                .collect();
            for (_, cid, inserted) in self.db.upsert_messages(&nms)? {
                if inserted {
                    touched.insert(cid);
                }
            }
        }
        if !known.is_empty() {
            let msgs = self.track(client.get_messages_batch(&known, MessageFormat::Minimal).await)?;
            for m in &msgs {
                let changed = if is_trashed(&m.label_ids) {
                    self.db.delete_message(account_id, &m.id)?
                } else {
                    self.db.update_labels(account_id, &m.id, &m.label_ids)?
                };
                if let Some(cid) = changed {
                    touched.insert(cid);
                }
            }
        }
        // Local-only messages in the window were deleted remotely. Use a slightly narrower local
        // window than the remote query so boundary messages are never deleted by mistake.
        let remote_set: HashSet<&String> = remote.iter().collect();
        for gid in self.db.gmail_ids_since(account_id, now_ms() - 6 * DAY_MS)? {
            if !remote_set.contains(&gid) {
                if let Some(cid) = self.db.delete_message(account_id, &gid)? {
                    touched.insert(cid);
                }
            }
        }
        self.db.set_history_id(account_id, &profile.history_id)?;

        if !touched.is_empty() {
            self.emit_conversations_changed(account_id);
            for cid in touched {
                self.queue_priority(account_id, cid);
                self.emit_messages_changed(cid, Vec::new());
            }
            self.refresh_badge();
        }
        Ok(())
    }
}
