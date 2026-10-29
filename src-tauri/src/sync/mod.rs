//! Sync engine: initial sync (metadata first, bodies lazily), history.list polling, body fetch
//! queue, older-mail fetch, read sync, offline detection. Emits events from `crate::events`.
mod bodies;
mod initial;
mod poll;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use tauri::async_runtime::JoinHandle;
use tauri::AppHandle;
use tauri_specta::Event;
use tokio::sync::Notify;

use crate::auth::AuthManager;
use crate::db::{Db, NewMessage};
use crate::error::{Error, Result};
use crate::events::{AccountsChangedEvent, ConversationsChangedEvent, MessagesChangedEvent, SyncStatusEvent};
use crate::gmail::ratelimit::{RateLimiter, UNITS_PER_MINUTE};
use crate::gmail::GmailClient;
use crate::mime::ParsedMetadata;
use crate::models::{SyncPhase, SyncStatus};

pub const POLL_ACTIVE_SECS: u64 = 20;
pub const POLL_BACKGROUND_SECS: u64 = 60;
pub const POLL_WITH_PUBSUB_SECS: u64 = 300;
/// Retry interval while offline.
const POLL_OFFLINE_SECS: u64 = 10;
/// Granularity of the timer loop (also the wall-clock sleep detection resolution).
const TICK: Duration = Duration::from_secs(5);

/// Per-account runtime state (rate limiter + body queue).
pub(crate) struct AccountRt {
    limiter: Arc<RateLimiter>,
    /// Conversation ids whose bodies should be fetched first (front = most urgent).
    priority: Mutex<VecDeque<i64>>,
    body_notify: Notify,
}

type OnlineHook = Arc<dyn Fn() + Send + Sync>;

pub struct SyncManager {
    app: AppHandle,
    db: Arc<Db>,
    auth: Arc<AuthManager>,
    http: reqwest::Client,
    rts: Mutex<HashMap<String, Arc<AccountRt>>>,
    statuses: Mutex<HashMap<String, SyncStatus>>,
    focused: AtomicBool,
    online: AtomicBool,
    /// True until the first successful API round trip has fired the online hook.
    first_ok_pending: AtomicBool,
    wake: Notify,
    /// Incremented by `trigger_now` (so no wake-up is ever missed).
    trigger_gen: AtomicU64,
    tasks: Mutex<HashMap<String, Vec<JoinHandle<()>>>>,
    /// Accounts whose tasks stopped because of `NeedsReauth`.
    stopped: Mutex<HashSet<String>>,
    online_hook: Mutex<Option<OnlineHook>>,
    /// account_id -> gmail ids whose UNREAD removal still has to reach Gmail.
    pending_read: Mutex<HashMap<String, HashSet<String>>>,
}

/// Effective polling interval.
pub(crate) fn poll_interval(focused: bool, pubsub: bool, online: bool) -> Duration {
    if !online {
        return Duration::from_secs(POLL_OFFLINE_SECS);
    }
    if pubsub {
        return Duration::from_secs(POLL_WITH_PUBSUB_SECS);
    }
    Duration::from_secs(if focused { POLL_ACTIVE_SECS } else { POLL_BACKGROUND_SECS })
}

/// Whether a poll is due. `elapsed` is measured with the wall clock so that time spent asleep
/// counts (a wake from sleep makes the next tick poll immediately). `None` = clock went backwards
/// or never polled.
pub(crate) fn poll_due(elapsed: Option<Duration>, interval: Duration) -> bool {
    elapsed.map_or(true, |e| e >= interval)
}

/// Convert parsed metadata into a DB row. None when no peer can be determined.
/// Trashed or spam messages are not shown; they are removed locally when Gmail reports them.
pub(crate) fn is_trashed(label_ids: &[String]) -> bool {
    label_ids.iter().any(|l| l == "TRASH" || l == "SPAM")
}

pub(crate) fn to_new_message(account_id: &str, p: &ParsedMetadata) -> Option<NewMessage> {
    if is_trashed(&p.label_ids) {
        return None;
    }
    let peer = p.peer.as_ref()?;
    Some(NewMessage {
        account_id: account_id.to_string(),
        gmail_id: p.gmail_id.clone(),
        thread_id: p.thread_id.clone(),
        rfc_message_id: p.rfc_message_id.clone(),
        references_hdr: p.references.clone(),
        peer_email: peer.email.clone(),
        peer_name: peer.name.clone(),
        from_email: p.from.email.clone(),
        from_name: p.from.name.clone(),
        to_emails: p.to.iter().map(|a| a.email.clone()).collect(),
        subject: p.subject.clone(),
        snippet: Some(p.snippet.clone()),
        date: p.date_ms,
        is_read: p.is_read,
        is_outgoing: p.is_outgoing,
        has_attachments: p.has_attachments,
        category: p.category.clone(),
        label_ids: p.label_ids.clone(),
    })
}

/// Should a newly stored message raise a notification (before the muted check)?
pub(crate) fn is_notifiable(m: &NewMessage, hidden_categories: &[String]) -> bool {
    !m.is_read
        && !m.is_outgoing
        && !hidden_categories.contains(&m.category)
        && !m.label_ids.iter().any(|l| l == "SPAM" || l == "DRAFT" || l == "TRASH")
}

impl SyncManager {
    pub fn new(app: AppHandle, db: Arc<Db>, auth: Arc<AuthManager>, http: reqwest::Client) -> Arc<Self> {
        Arc::new(SyncManager {
            app,
            db,
            auth,
            http,
            rts: Mutex::new(HashMap::new()),
            statuses: Mutex::new(HashMap::new()),
            focused: AtomicBool::new(true),
            online: AtomicBool::new(true),
            first_ok_pending: AtomicBool::new(true),
            wake: Notify::new(),
            trigger_gen: AtomicU64::new(0),
            tasks: Mutex::new(HashMap::new()),
            stopped: Mutex::new(HashSet::new()),
            online_hook: Mutex::new(None),
            pending_read: Mutex::new(HashMap::new()),
        })
    }

    /// Register a callback invoked on every offline→online transition and once after the first
    /// successful API round trip after start (so persisted outbox items are flushed). The
    /// commands/lib glue should register `sender.flush_outbox()` here. The callback runs on a
    /// sync task thread: it must return quickly (spawn async work itself).
    pub fn set_online_hook(&self, f: Box<dyn Fn() + Send + Sync>) {
        *self.online_hook.lock().unwrap() = Some(Arc::from(f));
    }

    /// Spawn background tasks for all accounts in the DB (initial sync if not done, polling,
    /// body worker, Pub/Sub if enabled, outbox retry hook). Call once at app start.
    pub fn start(self: &Arc<Self>) {
        match self.db.list_accounts() {
            Ok(accounts) => {
                for a in accounts {
                    if a.needs_reauth {
                        self.stopped.lock().unwrap().insert(a.id.clone());
                    } else {
                        self.spawn_account(&a.id);
                    }
                }
            }
            Err(e) => log::error!("sync start: list_accounts failed: {e}"),
        }
        tauri::async_runtime::spawn(crate::pubsub::run(Arc::clone(self)));
        self.refresh_badge();
    }

    /// A new account was logged in: run initial sync and start polling it.
    pub fn add_account(self: &Arc<Self>, account_id: &str) {
        let _ = self.db.set_needs_reauth(account_id, false);
        self.stopped.lock().unwrap().remove(account_id);
        self.spawn_account(account_id);
        let _ = AccountsChangedEvent {}.emit(&self.app);
    }

    /// Stop tasks for an account (DB rows are deleted by the caller).
    pub fn remove_account(&self, account_id: &str) {
        self.abort_tasks(account_id);
        self.rts.lock().unwrap().remove(account_id);
        self.statuses.lock().unwrap().remove(account_id);
        self.pending_read.lock().unwrap().remove(account_id);
        self.stopped.lock().unwrap().remove(account_id);
    }

    /// Gmail client for an account (shared per-account rate limiter).
    pub fn client(&self, account_id: &str) -> GmailClient {
        GmailClient::new(account_id.to_string(), self.http.clone(), self.auth.clone(), self.rt(account_id).limiter.clone())
    }

    /// Window focus changed → polling interval 20 s (focused) / 60 s (background).
    pub fn set_window_focused(&self, focused: bool) {
        self.focused.store(focused, Ordering::Relaxed);
    }

    /// Poll all accounts immediately (wake from sleep / network back / manual).
    pub fn trigger_now(&self) {
        self.trigger_gen.fetch_add(1, Ordering::SeqCst);
        self.wake.notify_waiters();
    }

    /// Fetch bodies of this conversation's messages with top priority.
    pub fn prioritize_conversation(&self, conversation_id: i64) {
        match self.db.get_conversation(conversation_id) {
            Ok(Some(c)) => self.queue_priority(&c.account_id, conversation_id),
            Ok(None) => {}
            Err(e) => log::warn!("prioritize_conversation: {e}"),
        }
    }

    /// Fetch mail older than what we have for this peer (`from:x OR to:x before:<oldest>`), one
    /// page (max 100). Returns number of newly stored messages (0 = reached the end).
    pub async fn fetch_older(&self, conversation_id: i64) -> Result<u32> {
        let conv = self
            .db
            .get_conversation(conversation_id)?
            .ok_or_else(|| Error::NotFound(format!("conversation {conversation_id}")))?;
        let account = self
            .db
            .get_account(&conv.account_id)?
            .ok_or_else(|| Error::NotFound(format!("account {}", conv.account_id)))?;
        let self_email = crate::mime::normalize_address(&account.email);
        let oldest_ms = match self.db.oldest_message_date(conversation_id)? {
            Some(d) => d,
            None => now_ms(),
        };
        let q = format!("from:{p} OR to:{p} before:{t}", p = conv.peer_email, t = oldest_ms / 1000);
        let client = self.client(&conv.account_id);
        let list = self.track(client.list_messages(&q, None, 100).await)?;
        let ids: Vec<String> = list.messages.into_iter().map(|m| m.id).collect();
        let existing: HashSet<String> = self.db.existing_gmail_ids(&conv.account_id, &ids)?.into_iter().collect();
        let unknown: Vec<String> = ids.into_iter().filter(|i| !existing.contains(i)).collect();
        if unknown.is_empty() {
            return Ok(0);
        }
        let msgs = self.track(client.get_messages_batch(&unknown, crate::gmail::types::MessageFormat::Metadata).await)?;
        let nms: Vec<NewMessage> = msgs
            .iter()
            .filter_map(|m| to_new_message(&conv.account_id, &crate::mime::parse_metadata(m, &self_email)))
            .collect();
        let res = self.db.upsert_messages(&nms)?;
        let mut count = 0u32;
        let mut touched: HashSet<i64> = HashSet::new();
        for (_, cid, inserted) in &res {
            if *inserted {
                touched.insert(*cid);
                if *cid == conversation_id {
                    count += 1;
                }
            }
        }
        for cid in &touched {
            self.queue_priority(&conv.account_id, *cid);
        }
        if !touched.is_empty() {
            self.emit_conversations_changed(&conv.account_id);
            self.refresh_badge();
        }
        Ok(count)
    }

    /// Mark local messages read and call messages.batchModify(remove UNREAD) once.
    /// When offline the remote update is retried on the next successful poll.
    pub async fn mark_read(&self, message_ids: &[i64]) -> Result<()> {
        if message_ids.is_empty() {
            return Ok(());
        }
        // Resolve accounts before/after: the rows persist, so order does not matter.
        let unread_gmail: HashSet<String> = self.db.mark_read(message_ids)?.into_iter().collect();
        let mut by_account: HashMap<String, Vec<String>> = HashMap::new();
        let mut accounts: HashSet<String> = HashSet::new();
        for id in message_ids {
            if let Some(m) = self.db.get_message(*id)? {
                accounts.insert(m.account_id.clone());
                if unread_gmail.contains(&m.gmail_id) {
                    by_account.entry(m.account_id).or_default().push(m.gmail_id);
                }
            }
        }
        for acc in &accounts {
            self.emit_conversations_changed(acc);
        }
        self.refresh_badge();
        for (acc, ids) in by_account {
            self.pending_read.lock().unwrap().entry(acc.clone()).or_default().extend(ids);
            self.flush_pending_read(&acc).await;
        }
        Ok(())
    }

    pub fn statuses(&self) -> Vec<SyncStatus> {
        let mut v: Vec<SyncStatus> = self.statuses.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| a.account_id.cmp(&b.account_id));
        v
    }

    /// Whether the last API call succeeded (used for offline send queueing).
    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }

    /// Recompute and set the Dock badge.
    pub fn refresh_badge(&self) {
        let hidden = self.db.get_settings().map(|s| s.hidden_categories).unwrap_or_default();
        match self.db.unread_total(&hidden) {
            Ok(n) => crate::notify::set_badge(&self.app, n),
            Err(e) => log::warn!("refresh_badge: {e}"),
        }
    }

    // ---------------------------------------------------------------- internals

    pub(crate) fn db(&self) -> &Arc<Db> {
        &self.db
    }

    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    fn rt(&self, account_id: &str) -> Arc<AccountRt> {
        self.rts
            .lock()
            .unwrap()
            .entry(account_id.to_string())
            .or_insert_with(|| {
                Arc::new(AccountRt {
                    limiter: Arc::new(RateLimiter::new(UNITS_PER_MINUTE)),
                    priority: Mutex::new(VecDeque::new()),
                    body_notify: Notify::new(),
                })
            })
            .clone()
    }

    fn queue_priority(&self, account_id: &str, conversation_id: i64) {
        let rt = self.rt(account_id);
        {
            let mut q = rt.priority.lock().unwrap();
            q.retain(|c| *c != conversation_id);
            q.push_front(conversation_id);
        }
        rt.body_notify.notify_one();
    }

    fn abort_tasks(&self, account_id: &str) {
        if let Some(hs) = self.tasks.lock().unwrap().remove(account_id) {
            for h in hs {
                h.abort();
            }
        }
    }

    fn spawn_account(self: &Arc<Self>, account_id: &str) {
        self.abort_tasks(account_id);
        let h1 = tauri::async_runtime::spawn(Arc::clone(self).account_task(account_id.to_string()));
        let h2 = tauri::async_runtime::spawn(Arc::clone(self).body_task(account_id.to_string()));
        self.tasks.lock().unwrap().insert(account_id.to_string(), vec![h1, h2]);
    }

    fn is_stopped(&self, account_id: &str) -> bool {
        self.stopped.lock().unwrap().contains(account_id)
    }

    /// Record the outcome of a network call: transport errors flip us offline.
    fn track<T>(&self, r: Result<T>) -> Result<T> {
        match &r {
            Ok(_) => self.set_online(true),
            Err(Error::Http(_)) => self.set_online(false),
            _ => {}
        }
        r
    }

    fn set_online(&self, v: bool) {
        let was = self.online.swap(v, Ordering::Relaxed);
        if v {
            let first = self.first_ok_pending.swap(false, Ordering::Relaxed);
            if !was || first {
                let hook = self.online_hook.lock().unwrap().clone();
                if let Some(h) = hook {
                    h();
                }
            }
        }
    }

    fn handle_reauth(&self, account_id: &str) {
        log::warn!("account {account_id} needs re-login");
        let _ = self.db.set_needs_reauth(account_id, true);
        self.stopped.lock().unwrap().insert(account_id.to_string());
        self.update_status(account_id, |s| {
            s.phase = SyncPhase::Error;
            s.message = Some("re-login required".into());
        });
        let _ = AccountsChangedEvent {}.emit(&self.app);
    }

    pub(crate) fn update_status(&self, account_id: &str, f: impl FnOnce(&mut SyncStatus)) {
        let st = {
            let mut map = self.statuses.lock().unwrap();
            let e = map.entry(account_id.to_string()).or_insert_with(|| SyncStatus {
                account_id: account_id.to_string(),
                phase: SyncPhase::Idle,
                fetched: 0,
                total: 0,
                ready: false,
                message: None,
            });
            f(e);
            e.clone()
        };
        let _ = SyncStatusEvent(st).emit(&self.app);
    }

    fn emit_conversations_changed(&self, account_id: &str) {
        let _ = ConversationsChangedEvent { account_id: account_id.to_string() }.emit(&self.app);
    }

    fn emit_messages_changed(&self, conversation_id: i64, message_ids: Vec<i64>) {
        let _ = MessagesChangedEvent { conversation_id, message_ids }.emit(&self.app);
    }

    /// Mark every unread message of a conversation read (also those not scrolled into view).
    pub async fn mark_conversation_read(&self, conversation_id: i64) -> Result<()> {
        let ids = self.db.unread_message_ids(conversation_id)?;
        self.mark_read(&ids).await
    }

    /// Move messages to the Gmail trash, then drop them locally. Per account, nothing is removed
    /// locally unless the remote call succeeded. Conversations left empty are removed.
    pub async fn trash_messages(&self, message_ids: &[i64]) -> Result<()> {
        let mut by_account: HashMap<String, Vec<String>> = HashMap::new();
        for id in message_ids {
            if let Some(m) = self.db.get_message(*id)? {
                by_account.entry(m.account_id).or_default().push(m.gmail_id);
            }
        }
        for (acc, gmail_ids) in by_account {
            self.track(self.client(&acc).trash_messages(&gmail_ids).await)?;
            let mut convs: HashSet<i64> = HashSet::new();
            for gid in &gmail_ids {
                if let Some(cid) = self.db.delete_message(&acc, gid)? {
                    convs.insert(cid);
                }
            }
            for cid in convs {
                if !self.db.delete_conversation_if_empty(cid)? {
                    self.emit_messages_changed(cid, vec![]);
                }
            }
            self.emit_conversations_changed(&acc);
        }
        self.refresh_badge();
        Ok(())
    }

    pub async fn trash_conversation(&self, conversation_id: i64) -> Result<()> {
        let ids = self.db.message_ids_of_conversation(conversation_id)?;
        self.trash_messages(&ids).await
    }

    /// Retry pending UNREAD removals for an account.
    async fn flush_pending_read(&self, account_id: &str) {
        let ids: Vec<String> = match self.pending_read.lock().unwrap().get(account_id) {
            Some(s) if !s.is_empty() => s.iter().cloned().collect(),
            _ => return,
        };
        let client = self.client(account_id);
        for chunk in ids.chunks(1000) {
            match self.track(client.batch_modify(chunk, &[], &["UNREAD"]).await) {
                Ok(()) => {
                    if let Some(s) = self.pending_read.lock().unwrap().get_mut(account_id) {
                        for i in chunk {
                            s.remove(i);
                        }
                    }
                }
                Err(Error::NeedsReauth(_)) => {
                    self.handle_reauth(account_id);
                    return;
                }
                Err(e) => {
                    log::warn!("batch_modify failed (will retry): {e}");
                    return;
                }
            }
        }
    }

    /// Per-account main task: initial sync, then the polling loop.
    async fn account_task(self: Arc<Self>, account_id: String) {
        let acct = match self.db.get_account(&account_id) {
            Ok(Some(a)) => a,
            _ => return,
        };
        let self_email = crate::mime::normalize_address(&acct.email);
        if !acct.initial_sync_done {
            loop {
                if self.is_stopped(&account_id) {
                    return;
                }
                match self.initial_sync(&account_id, &self_email).await {
                    Ok(()) => break,
                    Err(Error::NeedsReauth(_)) => {
                        self.handle_reauth(&account_id);
                        return;
                    }
                    Err(e) => {
                        log::warn!("initial sync failed for {account_id}: {e}");
                        if matches!(e, Error::Http(_)) {
                            self.set_online(false);
                        }
                        let msg = e.to_string();
                        self.update_status(&account_id, |s| {
                            s.phase = SyncPhase::Error;
                            s.message = Some(msg);
                        });
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                }
            }
        } else {
            self.update_status(&account_id, |s| {
                s.phase = SyncPhase::Idle;
                s.ready = true;
            });
        }

        let mut last_poll: Option<SystemTime> = None;
        let mut seen_gen = self.trigger_gen.load(Ordering::SeqCst);
        loop {
            if self.is_stopped(&account_id) {
                return;
            }
            let notified = self.wake.notified();
            let gen = self.trigger_gen.load(Ordering::SeqCst);
            let forced = gen != seen_gen;
            seen_gen = gen;
            let pubsub = self.db.get_settings().map(|s| s.pubsub_enabled).unwrap_or(false);
            let interval = poll_interval(self.focused.load(Ordering::Relaxed), pubsub, self.is_online());
            let elapsed = last_poll.and_then(|t| SystemTime::now().duration_since(t).ok());
            if forced || poll_due(elapsed, interval) {
                match self.poll_account(&account_id).await {
                    Ok(()) => {
                        self.set_online(true);
                        self.flush_pending_read(&account_id).await;
                        self.update_status(&account_id, |s| {
                            if s.phase == SyncPhase::Error {
                                s.phase = SyncPhase::Idle;
                                s.message = None;
                            }
                        });
                    }
                    Err(Error::NeedsReauth(_)) => {
                        self.handle_reauth(&account_id);
                        return;
                    }
                    Err(Error::Http(e)) => {
                        log::info!("poll offline: {e}");
                        self.set_online(false);
                    }
                    Err(e) => log::warn!("poll failed for {account_id}: {e}"),
                }
                last_poll = Some(SystemTime::now());
            }
            tokio::select! {
                _ = notified => {}
                _ = tokio::time::sleep(TICK) => {}
            }
        }
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mime::Address;

    fn meta(peer: Option<Address>) -> ParsedMetadata {
        ParsedMetadata {
            gmail_id: "g1".into(),
            thread_id: "t1".into(),
            rfc_message_id: Some("<a@b>".into()),
            references: None,
            from: Address { email: "a@x.com".into(), name: Some("A".into()) },
            to: vec![Address { email: "me@x.com".into(), name: None }],
            cc: vec![],
            subject: Some("s".into()),
            snippet: "snip".into(),
            date_ms: 123,
            label_ids: vec!["INBOX".into(), "UNREAD".into()],
            is_read: false,
            is_outgoing: false,
            category: "primary".into(),
            has_attachments: false,
            peer,
        }
    }

    #[test]
    fn new_message_conversion() {
        let p = meta(Some(Address { email: "a@x.com".into(), name: Some("A".into()) }));
        let m = to_new_message("acc", &p).unwrap();
        assert_eq!(m.peer_email, "a@x.com");
        assert_eq!(m.to_emails, vec!["me@x.com"]);
        assert_eq!(m.snippet.as_deref(), Some("snip"));
        assert!(to_new_message("acc", &meta(None)).is_none());
    }

    #[test]
    fn notifiable() {
        let p = meta(Some(Address { email: "a@x.com".into(), name: None }));
        let mut m = to_new_message("acc", &p).unwrap();
        assert!(is_notifiable(&m, &["promotions".to_string()]));
        m.category = "promotions".into();
        assert!(!is_notifiable(&m, &["promotions".to_string()]));
        m.category = "primary".into();
        m.is_read = true;
        assert!(!is_notifiable(&m, &[]));
    }

    #[test]
    fn intervals() {
        assert_eq!(poll_interval(true, false, true), Duration::from_secs(20));
        assert_eq!(poll_interval(false, false, true), Duration::from_secs(60));
        assert_eq!(poll_interval(true, true, true), Duration::from_secs(300));
        assert_eq!(poll_interval(true, true, false), Duration::from_secs(10));
        assert!(poll_due(None, Duration::from_secs(20)));
        assert!(poll_due(Some(Duration::from_secs(3600)), Duration::from_secs(20)));
        assert!(!poll_due(Some(Duration::from_secs(5)), Duration::from_secs(20)));
    }
}
