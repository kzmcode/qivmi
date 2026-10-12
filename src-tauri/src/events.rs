//! Events emitted from Rust to the frontend (typed via tauri-specta).
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::models::SyncStatus;

/// Sync progress for one account.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusEvent(pub SyncStatus);

/// The conversation list for an account changed (new mail, read state, mute...).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct ConversationsChangedEvent {
    pub account_id: String,
}

/// Messages in a conversation were added/updated (new mail, body fetched, read state).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct MessagesChangedEvent {
    pub conversation_id: i64,
    /// Message ids (local) whose content changed; empty = reload.
    pub message_ids: Vec<i64>,
}

/// Account requires re-login (invalid_grant).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct AccountsChangedEvent {}

/// Ask the UI to open a conversation (e.g. notification clicked).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct OpenConversationEvent {
    pub account_id: String,
    pub conversation_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    /// Waiting out the undo window.
    Pending,
    Sending,
    Sent,
    Cancelled,
    /// Offline: queued, will retry when online.
    Queued,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct SendStatusEvent {
    pub pending_id: String,
    pub state: SendState,
    pub conversation_id: Option<i64>,
    pub message: Option<String>,
}
