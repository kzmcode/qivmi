//! Tauri commands exposed to the frontend. Keep them thin: delegate to db / sync / send / auth.
use tauri::{AppHandle, State};

use crate::error::CmdResult;
use crate::models::*;
use crate::state::AppState;

// ---------- setup / accounts ----------

/// Onboarding state: client registered?, accounts, gcloud availability.
#[tauri::command]
#[specta::specta]
pub async fn get_setup_status(state: State<'_, AppState>) -> CmdResult<SetupStatus> { let _ = state; todo!() }

/// Import a `client_secret_*.json`. `path` is a local file path (from file picker / drop).
#[tauri::command]
#[specta::specta]
pub async fn import_client_credentials(state: State<'_, AppState>, path: String) -> CmdResult<ClientInfo> { let _ = (state, path); todo!() }

/// Delete the registered OAuth client from the keychain.
#[tauri::command]
#[specta::specta]
pub async fn remove_client_credentials(state: State<'_, AppState>) -> CmdResult<()> { let _ = state; todo!() }

/// Delete a local file (offer to delete the downloaded client_secret JSON after import).
#[tauri::command]
#[specta::specta]
pub async fn delete_file(path: String) -> CmdResult<()> { let _ = path; todo!() }

/// Interactive Google login in the browser; on success the account is stored and initial sync starts.
#[tauri::command]
#[specta::specta]
pub async fn add_account(app: AppHandle, state: State<'_, AppState>) -> CmdResult<AccountInfo> { let _ = (app, state); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn list_accounts(state: State<'_, AppState>) -> CmdResult<Vec<AccountInfo>> { let _ = state; todo!() }

/// Log out + delete local data for the account.
#[tauri::command]
#[specta::specta]
pub async fn remove_account(state: State<'_, AppState>, account_id: String) -> CmdResult<()> { let _ = (state, account_id); todo!() }

// ---------- conversations / messages ----------

#[tauri::command]
#[specta::specta]
pub async fn list_conversations(state: State<'_, AppState>, account_id: String, query: ConversationQuery) -> CmdResult<Vec<ConversationSummary>> { let _ = (state, account_id, query); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn get_conversation(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<ConversationSummary> { let _ = (state, conversation_id); todo!() }

/// Page of 50 (default) messages older than `before` (newest page when None). Also prioritizes
/// body fetch for this conversation.
#[tauri::command]
#[specta::specta]
pub async fn get_messages(state: State<'_, AppState>, conversation_id: i64, before: Option<MessageCursor>, limit: Option<i64>) -> CmdResult<MessagePage> { let _ = (state, conversation_id, before, limit); todo!() }

/// Messages newer than `after` (to append new mail to an open chat).
#[tauri::command]
#[specta::specta]
pub async fn get_messages_after(state: State<'_, AppState>, conversation_id: i64, after: MessageCursor) -> CmdResult<MessagePage> { let _ = (state, conversation_id, after); todo!() }

/// Page centered on a message (search result jump).
#[tauri::command]
#[specta::specta]
pub async fn get_messages_around(state: State<'_, AppState>, message_id: i64) -> CmdResult<MessagePage> { let _ = (state, message_id); todo!() }

/// Re-read specific messages (after MessagesChangedEvent with ids).
#[tauri::command]
#[specta::specta]
pub async fn get_messages_by_ids(state: State<'_, AppState>, message_ids: Vec<i64>) -> CmdResult<Vec<MessageView>> { let _ = (state, message_ids); todo!() }

/// Fetch older mail (> 1 year) for this peer from Gmail. Returns count stored (0 = no more).
#[tauri::command]
#[specta::specta]
pub async fn fetch_older_messages(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<u32> { let _ = (state, conversation_id); todo!() }

/// Sanitized HTML document for the sandboxed iframe. Remote resources are blocked unless the
/// conversation allows remote images; inline `cid:` images are resolved to data: URIs.
#[tauri::command]
#[specta::specta]
pub async fn get_message_html(state: State<'_, AppState>, message_id: i64) -> CmdResult<HtmlContent> { let _ = (state, message_id); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn mark_read(state: State<'_, AppState>, message_ids: Vec<i64>) -> CmdResult<()> { let _ = (state, message_ids); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn set_muted(state: State<'_, AppState>, conversation_id: i64, muted: bool) -> CmdResult<()> { let _ = (state, conversation_id, muted); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn set_allow_remote_images(state: State<'_, AppState>, conversation_id: i64, allow: bool) -> CmdResult<()> { let _ = (state, conversation_id, allow); todo!() }

// ---------- attachments ----------

/// Download to the temp dir and open with the default app.
#[tauri::command]
#[specta::specta]
pub async fn open_attachment(app: AppHandle, state: State<'_, AppState>, attachment_id: i64) -> CmdResult<()> { let _ = (app, state, attachment_id); todo!() }

/// Download and write to `dest_path` (chosen by the frontend via the save dialog).
#[tauri::command]
#[specta::specta]
pub async fn save_attachment(state: State<'_, AppState>, attachment_id: i64, dest_path: String) -> CmdResult<()> { let _ = (state, attachment_id, dest_path); todo!() }

/// Size of local files (for the 25 MB check in the composer).
#[tauri::command]
#[specta::specta]
pub async fn file_sizes(paths: Vec<String>) -> CmdResult<Vec<i64>> { let _ = paths; todo!() }

// ---------- search ----------

#[tauri::command]
#[specta::specta]
pub async fn search_messages(state: State<'_, AppState>, query: SearchQuery) -> CmdResult<Vec<SearchHit>> { let _ = (state, query); todo!() }

// ---------- sending ----------

#[tauri::command]
#[specta::specta]
pub async fn send_message(state: State<'_, AppState>, request: SendRequest) -> CmdResult<SendTicket> { let _ = (state, request); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn cancel_send(state: State<'_, AppState>, pending_id: String) -> CmdResult<bool> { let _ = (state, pending_id); todo!() }

/// Reply defaults for a conversation: recipient and "Re: <subject>".
#[tauri::command]
#[specta::specta]
pub async fn get_reply_context(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<ReplyContext> { let _ = (state, conversation_id); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn save_draft(state: State<'_, AppState>, conversation_id: i64, content_json: String) -> CmdResult<()> { let _ = (state, conversation_id, content_json); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn get_draft(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<Option<Draft>> { let _ = (state, conversation_id); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn delete_draft(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<()> { let _ = (state, conversation_id); todo!() }

// ---------- settings / sync / misc ----------

#[tauri::command]
#[specta::specta]
pub async fn get_settings(state: State<'_, AppState>) -> CmdResult<Settings> { let _ = state; todo!() }

/// Save settings; refreshes badge and emits ConversationsChangedEvent for all accounts.
#[tauri::command]
#[specta::specta]
pub async fn update_settings(state: State<'_, AppState>, settings: Settings) -> CmdResult<()> { let _ = (state, settings); todo!() }

#[tauri::command]
#[specta::specta]
pub async fn get_sync_status(state: State<'_, AppState>) -> CmdResult<Vec<SyncStatus>> { let _ = state; todo!() }

#[tauri::command]
#[specta::specta]
pub async fn sync_now(state: State<'_, AppState>) -> CmdResult<()> { let _ = state; todo!() }

/// Detect a newer `brew` installed version than the running app (re-install banner).
#[tauri::command]
#[specta::specta]
pub async fn check_app_update() -> CmdResult<Option<AppUpdateInfo>> { todo!() }
