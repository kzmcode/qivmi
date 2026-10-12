//! Outgoing mail: 5-second undo window, build MIME, send, offline outbox retry.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use tauri::AppHandle;
use tauri_specta::Event;

use crate::db::{Db, NewAttachment, NewMessage};
use crate::error::{Error, Result};
use crate::events::{ConversationsChangedEvent, MessagesChangedEvent, SendState, SendStatusEvent};
use crate::gmail::types::{MessageFormat, SentMessage};
use crate::mime::{self, OutgoingMail, OutgoingPart};
use crate::models::{SendRequest, SendTicket};
use crate::sync::SyncManager;

pub const UNDO_WINDOW_MS: i64 = 5_000;
/// Total attachment size limit.
pub const MAX_ATTACHMENT_BYTES: u64 = 25 * 1024 * 1024;
/// Outbox rows are dropped after this many failed attempts.
const MAX_OUTBOX_ATTEMPTS: i64 = 5;

pub struct Sender {
    app: AppHandle,
    db: Arc<Db>,
    sync: Arc<SyncManager>,
    /// pending_id -> conversation_id (present while in the undo window).
    pending: Mutex<HashMap<String, Option<i64>>>,
    flushing: tokio::sync::Mutex<()>,
}

enum Outcome {
    Sent(SentMessage),
    Queued,
}

fn base64_decoded_len(s: &str) -> u64 {
    (s.len() as u64) * 3 / 4
}

impl Sender {
    pub fn new(app: AppHandle, db: Arc<Db>, sync: Arc<SyncManager>) -> Arc<Self> {
        Arc::new(Sender { app, db, sync, pending: Mutex::new(HashMap::new()), flushing: tokio::sync::Mutex::new(()) })
    }

    fn emit(&self, pending_id: &str, state: SendState, conversation_id: Option<i64>, message: Option<String>) {
        let _ = SendStatusEvent { pending_id: pending_id.to_string(), state, conversation_id, message }.emit(&self.app);
    }

    /// Validate (25 MB limit), schedule the send after UNDO_WINDOW_MS and return a ticket.
    /// Emits SendStatusEvent (pending → sending → sent | queued | failed). On success, the sent
    /// message is fetched and stored so it appears in the chat; the draft is deleted.
    pub fn enqueue(self: &Arc<Self>, req: SendRequest) -> Result<SendTicket> {
        if req.to.iter().all(|t| t.trim().is_empty()) {
            return Err(Error::Invalid("宛先を入力してください".into()));
        }
        let mut total: u64 = 0;
        for a in &req.attachments {
            total += std::fs::metadata(&a.path)
                .map_err(|e| Error::Invalid(format!("添付ファイルを読み込めません ({}): {e}", a.path)))?
                .len();
        }
        for i in &req.inline_images {
            total += base64_decoded_len(&i.data_base64);
        }
        if total > MAX_ATTACHMENT_BYTES {
            return Err(Error::Invalid("添付ファイルの合計サイズが 25MB を超えています".into()));
        }

        let pending_id = format!("{:032x}", rand::random::<u128>());
        let conv = req.conversation_id;
        self.pending.lock().unwrap().insert(pending_id.clone(), conv);
        self.emit(&pending_id, SendState::Pending, conv, None);

        let this = self.clone();
        let pid = pending_id.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(UNDO_WINDOW_MS as u64)).await;
            // Removal is the arbiter between cancel() and the timer.
            if this.pending.lock().unwrap().remove(&pid).is_none() {
                return;
            }
            this.run_send(&pid, req).await;
        });
        Ok(SendTicket { pending_id, undo_window_ms: UNDO_WINDOW_MS })
    }

    /// Cancel within the undo window. Returns false if already sending/sent.
    pub fn cancel(&self, pending_id: &str) -> bool {
        let removed = self.pending.lock().unwrap().remove(pending_id);
        match removed {
            Some(conv) => {
                self.emit(pending_id, SendState::Cancelled, conv, None);
                true
            }
            None => false,
        }
    }

    async fn run_send(&self, pid: &str, req: SendRequest) {
        let conv = req.conversation_id;
        let account_id = req.account_id.clone();
        self.emit(pid, SendState::Sending, conv, None);
        match self.try_send(&req).await {
            Ok(Outcome::Sent(sent)) => {
                let conv_id = self.store_sent(&account_id, &sent, conv).await.or(conv);
                if let Some(c) = conv {
                    let _ = self.db.delete_draft(c);
                }
                self.emit(pid, SendState::Sent, conv_id, None);
            }
            Ok(Outcome::Queued) => self.emit(pid, SendState::Queued, conv, None),
            Err(e) => {
                log::warn!("send failed: {e}");
                self.emit(pid, SendState::Failed, conv, Some(e.to_string()));
            }
        }
    }

    async fn try_send(&self, req: &SendRequest) -> Result<Outcome> {
        let account = self
            .db
            .get_account(&req.account_id)?
            .ok_or_else(|| Error::NotFound(format!("account {}", req.account_id)))?;
        let (mut in_reply_to, mut references, mut thread_id) = (None, None, None);
        if let Some(c) = req.conversation_id {
            if let Some(row) = self.db.reply_target(c)? {
                if let Some(mid) = row.rfc_message_id.clone() {
                    let refs = format!("{} {}", row.references_hdr.clone().unwrap_or_default(), mid);
                    references = Some(refs.trim().to_string());
                    in_reply_to = Some(mid);
                }
                thread_id = Some(row.thread_id.clone());
            }
        }
        let mut attachments = Vec::new();
        for a in &req.attachments {
            let data = tokio::fs::read(&a.path).await?;
            let filename = Path::new(&a.path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "attachment".into());
            let mime_type = mime::build::guess_mime(&filename);
            attachments.push(OutgoingPart { filename, mime_type, data, content_id: None });
        }
        let mut inline_images = Vec::new();
        for i in &req.inline_images {
            let data = base64::engine::general_purpose::STANDARD
                .decode(i.data_base64.trim())
                .map_err(|e| Error::Invalid(format!("画像データが不正です: {e}")))?;
            inline_images.push(OutgoingPart {
                filename: i.content_id.clone(),
                mime_type: i.mime_type.clone(),
                data,
                content_id: Some(i.content_id.clone()),
            });
        }
        let mail = OutgoingMail {
            from_email: account.email.clone(),
            from_name: account.display_name.clone(),
            to: req.to.clone(),
            cc: req.cc.clone(),
            subject: req.subject.clone(),
            text: req.text.clone(),
            html: req.html.clone(),
            in_reply_to,
            references,
            inline_images,
            attachments,
        };
        let raw = mime::build_message(&mail)?;
        match self.sync.client(&req.account_id).send_raw(&raw, thread_id.as_deref()).await {
            Ok(sent) => Ok(Outcome::Sent(sent)),
            Err(Error::Http(e)) => {
                log::info!("offline, queueing message: {e}");
                self.db.outbox_push(&req.account_id, req.conversation_id, &raw, thread_id.as_deref())?;
                Ok(Outcome::Queued)
            }
            Err(e) => Err(e),
        }
    }

    /// Fetch the sent message and store it; emits changed events. Returns its conversation id.
    async fn store_sent(&self, account_id: &str, sent: &SentMessage, hint: Option<i64>) -> Option<i64> {
        let res: Result<i64> = async {
            let account = self
                .db
                .get_account(account_id)?
                .ok_or_else(|| Error::NotFound(format!("account {account_id}")))?;
            let self_email = mime::normalize_address(&account.email);
            let msg = self.sync.client(account_id).get_message(&sent.id, MessageFormat::Full).await?;
            let md = mime::parse_metadata(&msg, &self_email);
            let peer = md.peer.clone().ok_or_else(|| Error::Other("no peer for sent message".into()))?;
            let nm = NewMessage {
                account_id: account_id.to_string(),
                gmail_id: md.gmail_id.clone(),
                thread_id: md.thread_id.clone(),
                rfc_message_id: md.rfc_message_id.clone(),
                references_hdr: md.references.clone(),
                peer_email: peer.email,
                peer_name: peer.name,
                from_email: md.from.email.clone(),
                from_name: md.from.name.clone(),
                to_emails: md.to.iter().map(|a| a.email.clone()).collect(),
                subject: md.subject.clone(),
                snippet: Some(md.snippet.clone()),
                date: md.date_ms,
                is_read: md.is_read,
                is_outgoing: md.is_outgoing,
                has_attachments: md.has_attachments,
                category: md.category.clone(),
                label_ids: md.label_ids.clone(),
            };
            let (mid, cid, _) = self.db.upsert_message(&nm)?;
            let body = mime::parse_full(&msg);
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
                mid,
                &body.body_text,
                body.quoted_text.as_deref(),
                body.html_sanitized.as_deref(),
                body.html_only,
                &atts,
            )?;
            let _ = MessagesChangedEvent { conversation_id: cid, message_ids: vec![mid] }.emit(&self.app);
            Ok(cid)
        }
        .await;
        let _ = ConversationsChangedEvent { account_id: account_id.to_string() }.emit(&self.app);
        match res {
            Ok(c) => Some(c),
            Err(e) => {
                log::warn!("failed to store sent message: {e}");
                if let Some(c) = hint {
                    let _ = MessagesChangedEvent { conversation_id: c, message_ids: vec![] }.emit(&self.app);
                }
                None
            }
        }
    }

    /// Retry queued outbox messages (called by the sync engine when back online).
    pub async fn flush_outbox(&self) -> Result<()> {
        let Ok(_guard) = self.flushing.try_lock() else { return Ok(()) };
        for row in self.db.outbox_list()? {
            let pid = format!("outbox-{}", row.id);
            match self.sync.client(&row.account_id).send_raw(&row.raw, row.thread_id.as_deref()).await {
                Ok(sent) => {
                    self.db.outbox_remove(row.id)?;
                    let conv = self.store_sent(&row.account_id, &sent, row.conversation_id).await.or(row.conversation_id);
                    if let Some(c) = row.conversation_id {
                        let _ = self.db.delete_draft(c);
                    }
                    self.emit(&pid, SendState::Sent, conv, None);
                }
                Err(Error::Http(_)) => break,
                Err(e) => {
                    log::warn!("outbox send failed: {e}");
                    if row.attempts + 1 >= MAX_OUTBOX_ATTEMPTS {
                        self.db.outbox_remove(row.id)?;
                        self.emit(&pid, SendState::Failed, row.conversation_id, Some(e.to_string()));
                    } else {
                        self.db.outbox_bump_attempts(row.id)?;
                    }
                }
            }
        }
        Ok(())
    }
}
