//! Tauri commands exposed to the frontend. Keep them thin: delegate to db / sync / send / auth.
use std::path::{Path, PathBuf};

use base64::Engine;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use tauri_specta::Event;

use crate::auth::SCOPE_PUBSUB;
use crate::error::{CmdResult, Error};
use crate::events::{AccountsChangedEvent, ConversationsChangedEvent};
use crate::models::*;
use crate::state::AppState;

const MAX_CLIENT_JSON_BYTES: u64 = 64 * 1024;
const MAX_INLINE_IMAGE_BYTES: usize = 5 * 1024 * 1024;

// ---------- pure helpers ----------

fn account_info(a: crate::db::AccountRow) -> AccountInfo {
    AccountInfo { id: a.id, email: a.email, display_name: a.display_name, needs_reauth: a.needs_reauth }
}

/// "Re: <subject>" unless the subject already starts with Re:/RE:/Re： (case-insensitive).
fn reply_subject(subject: Option<&str>) -> String {
    let s = subject.unwrap_or("").trim();
    if s.is_empty() {
        return "Re:".into();
    }
    let lower = s.to_lowercase();
    if lower.starts_with("re:") || lower.starts_with("re：") {
        s.to_string()
    } else {
        format!("Re: {s}")
    }
}

/// Parse "1.2.3" into numeric components (non-numeric suffixes ignored).
fn parse_version(v: &str) -> Vec<u64> {
    v.trim()
        .split('.')
        .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0))
        .collect()
}

/// True if `a` is strictly newer than `b`.
fn version_gt(a: &str, b: &str) -> bool {
    let (mut x, mut y) = (parse_version(a), parse_version(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x > y
}

/// Extract CFBundleShortVersionString from an XML Info.plist.
fn plist_short_version(plist: &str) -> Option<String> {
    let key = plist.find("<key>CFBundleShortVersionString</key>")?;
    let rest = &plist[key..];
    let s = rest.find("<string>")? + "<string>".len();
    let e = rest[s..].find("</string>")?;
    Some(rest[s..s + e].trim().to_string())
}

fn clean_cid(cid: &str) -> &str {
    cid.trim().trim_start_matches('<').trim_end_matches('>')
}

/// Whether `html` references `cid:<cid>`.
fn references_cid(html: &str, cid: &str) -> bool {
    find_cid(html, cid).is_some()
}

fn is_cid_terminator(c: char) -> bool {
    matches!(c, '"' | '\'' | ')' | '>' | ' ' | '&' | '\n' | '\t' | ',' | ';')
}

fn find_cid(html: &str, cid: &str) -> Option<usize> {
    let needle = format!("cid:{cid}");
    let mut from = 0;
    while let Some(i) = html[from..].find(&needle) {
        let pos = from + i;
        let after = &html[pos + needle.len()..];
        if after.chars().next().map_or(true, is_cid_terminator) {
            return Some(pos);
        }
        from = pos + needle.len();
    }
    None
}

/// Replace every `cid:<cid>` reference (exact id) with `data_uri`.
fn replace_cid(html: &str, cid: &str, data_uri: &str) -> String {
    let needle_len = "cid:".len() + cid.len();
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    loop {
        match find_cid(rest, cid) {
            Some(p) => {
                out.push_str(&rest[..p]);
                out.push_str(data_uri);
                rest = &rest[p + needle_len..];
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

fn wrap_html_document(body: &str, allow_remote: bool) -> String {
    let img_src = if allow_remote { "data: https: http:" } else { "data:" };
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src {img_src}; style-src 'unsafe-inline'\">\
<base target=\"_blank\">\
<style>:root{{color-scheme:light}}\
html,body{{background:#fff;color:#222}}\
body{{margin:0;padding:12px;font-family:-apple-system,BlinkMacSystemFont,'Helvetica Neue','Hiragino Sans',sans-serif;font-size:14px;line-height:1.5;word-wrap:break-word;overflow-wrap:anywhere}}\
table{{max-width:100%}}\
img{{max-width:100%;height:auto}}</style></head><body>{body}</body></html>"
    )
}

fn sanitize_filename(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c == '/' || c == '\\' || c == ':' || c.is_control() { '_' } else { c })
        .collect();
    let s = s.trim().trim_start_matches('.').to_string();
    if s.is_empty() {
        "attachment".into()
    } else {
        s
    }
}

/// Mark a file written from an untrusted email attachment with `com.apple.quarantine`, so
/// Gatekeeper / LaunchServices treat it as downloaded content (warns before running apps,
/// scripts, `.terminal` files, archives containing apps, …). Mirrors what Mail.app does.
/// `LSFileQuarantineEnabled` in Info.plist does the same automatically; this is a fallback.
fn quarantine(path: &Path) -> crate::error::Result<()> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let value = format!("0083;{secs:x};qivmi;");
    match std::process::Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine", &value])
        .arg(path)
        .status()
    {
        Ok(s) if s.success() => Ok(()),
        other => Err(Error::Other(format!("添付ファイルに安全属性を設定できませんでした: {other:?}"))),
    }
}

/// Apply quarantine before writing untrusted bytes, including when overwriting a saved file.
fn write_attachment(path: &Path, bytes: &[u8]) -> crate::error::Result<()> {
    write_attachment_with(path, bytes, quarantine)
}

fn write_attachment_with(path: &Path, bytes: &[u8], protect: impl FnOnce(&Path) -> crate::error::Result<()>) -> crate::error::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    protect(path)?;
    file.set_len(0)?;
    file.write_all(bytes)?;
    Ok(())
}

fn is_client_secret_name(name: &str) -> bool {
    name.starts_with("client_secret") && name.ends_with(".json")
}

fn gcloud_available() -> bool {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.push("/opt/homebrew/bin".into());
    dirs.push("/usr/local/bin".into());
    if let Some(h) = dirs::home_dir() {
        dirs.push(h.join("google-cloud-sdk/bin"));
    }
    dirs.iter().any(|d| d.join("gcloud").is_file())
}

fn brew_installed_version() -> Option<String> {
    for brew in ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"] {
        if !Path::new(brew).exists() {
            continue;
        }
        let out = std::process::Command::new(brew).arg("--prefix").output().ok()?;
        if !out.status.success() {
            continue;
        }
        let prefix = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let plist = Path::new(&prefix).join("opt/qivmi/Qivmi.app/Contents/Info.plist");
        if let Ok(text) = std::fs::read_to_string(&plist) {
            return plist_short_version(&text);
        }
    }
    None
}

fn emit_accounts_changed(app: &AppHandle) {
    let _ = AccountsChangedEvent {}.emit(app);
}

// ---------- setup / accounts ----------

/// Onboarding state: client registered?, accounts, gcloud availability.
#[tauri::command]
#[specta::specta]
pub async fn get_setup_status(state: State<'_, AppState>) -> CmdResult<SetupStatus> {
    let client = state.auth.client_info()?;
    let accounts = state.db.list_accounts()?.into_iter().map(account_info).collect();
    let gcloud = tokio::task::spawn_blocking(gcloud_available).await.unwrap_or(false);
    Ok(SetupStatus { client, accounts, gcloud_available: gcloud })
}

/// Import a `client_secret_*.json`. `path` is a local file path (from file picker / drop).
#[tauri::command]
#[specta::specta]
pub async fn import_client_credentials(state: State<'_, AppState>, path: String) -> CmdResult<ClientInfo> {
    let meta = tokio::fs::metadata(&path).await.map_err(Error::from)?;
    if meta.len() > MAX_CLIENT_JSON_BYTES {
        return Err(Error::Invalid("ファイルが大きすぎます (最大 64KB)".into()).into());
    }
    let json = tokio::fs::read_to_string(&path).await.map_err(Error::from)?;
    Ok(state.auth.import_client(&json)?)
}

/// Delete the registered OAuth client from the keychain.
#[tauri::command]
#[specta::specta]
pub async fn remove_client_credentials(state: State<'_, AppState>) -> CmdResult<()> {
    Ok(state.auth.remove_client()?)
}

/// Delete a local file (offer to delete the downloaded client_secret JSON after import).
#[tauri::command]
#[specta::specta]
pub async fn delete_file(path: String) -> CmdResult<()> {
    let p = Path::new(&path);
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !is_client_secret_name(name) {
        return Err(Error::Invalid("このファイルは削除できません".into()).into());
    }
    tokio::fs::remove_file(p).await.map_err(Error::from)?;
    Ok(())
}

/// Interactive Google login in the browser; on success the account is stored and initial sync starts.
#[tauri::command]
#[specta::specta]
pub async fn add_account(app: AppHandle, state: State<'_, AppState>) -> CmdResult<AccountInfo> {
    let settings = state.db.get_settings()?;
    let extra: Vec<&str> = if settings.pubsub_enabled { vec![SCOPE_PUBSUB] } else { vec![] };
    let opener_app = app.clone();
    let res = state
        .auth
        .login(&extra, move |url| {
            let _ = opener_app.opener().open_url(url, None::<&str>);
        })
        .await?;
    state.db.upsert_account(&res.account_id, &res.email, res.display_name.as_deref())?;
    state.db.set_needs_reauth(&res.account_id, false)?;
    state.sync.add_account(&res.account_id);
    emit_accounts_changed(&app);
    Ok(AccountInfo {
        id: res.account_id,
        email: res.email,
        display_name: res.display_name,
        needs_reauth: false,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn list_accounts(state: State<'_, AppState>) -> CmdResult<Vec<AccountInfo>> {
    Ok(state.db.list_accounts()?.into_iter().map(account_info).collect())
}

/// Log out + delete local data for the account.
#[tauri::command]
#[specta::specta]
pub async fn remove_account(app: AppHandle, state: State<'_, AppState>, account_id: String) -> CmdResult<()> {
    state.sync.remove_account(&account_id);
    state.auth.logout(&account_id).await?;
    state.db.delete_account(&account_id)?;
    emit_accounts_changed(&app);
    state.sync.refresh_badge();
    Ok(())
}

// ---------- conversations / messages ----------

#[tauri::command]
#[specta::specta]
pub async fn list_conversations(state: State<'_, AppState>, account_id: String, query: ConversationQuery) -> CmdResult<Vec<ConversationSummary>> {
    let hidden = state.db.get_settings()?.hidden_categories;
    Ok(state.db.list_conversations(&account_id, &hidden, &query)?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_conversation(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<ConversationSummary> {
    state
        .db
        .get_conversation(conversation_id)?
        .ok_or_else(|| Error::NotFound(format!("conversation {conversation_id}")).into())
}

/// Page of 50 (default) messages older than `before` (newest page when None). Also prioritizes
/// body fetch for this conversation.
#[tauri::command]
#[specta::specta]
pub async fn get_messages(state: State<'_, AppState>, conversation_id: i64, before: Option<MessageCursor>, limit: Option<i64>) -> CmdResult<MessagePage> {
    let limit = limit.unwrap_or(50).clamp(1, 200);
    state.sync.prioritize_conversation(conversation_id);
    Ok(state.db.get_messages_page(conversation_id, before.as_ref(), limit)?)
}

/// Messages newer than `after` (to append new mail to an open chat).
#[tauri::command]
#[specta::specta]
pub async fn get_messages_after(state: State<'_, AppState>, conversation_id: i64, after: MessageCursor) -> CmdResult<MessagePage> {
    Ok(state.db.get_messages_after(conversation_id, &after, 200)?)
}

/// Page centered on a message (search result jump).
#[tauri::command]
#[specta::specta]
pub async fn get_messages_around(state: State<'_, AppState>, message_id: i64) -> CmdResult<MessagePage> {
    if let Some(m) = state.db.get_message(message_id)? {
        state.sync.prioritize_conversation(m.conversation_id);
    }
    Ok(state.db.get_messages_around(message_id, 50)?)
}

/// Re-read specific messages (after MessagesChangedEvent with ids).
#[tauri::command]
#[specta::specta]
pub async fn get_messages_by_ids(state: State<'_, AppState>, message_ids: Vec<i64>) -> CmdResult<Vec<MessageView>> {
    let mut out = Vec::new();
    for id in message_ids {
        let page = state.db.get_messages_around(id, 1)?;
        if let Some(m) = page.messages.into_iter().find(|m| m.id == id) {
            out.push(m);
        }
    }
    Ok(out)
}

/// Fetch older mail (> 1 year) for this peer from Gmail. Returns count stored (0 = no more).
#[tauri::command]
#[specta::specta]
pub async fn fetch_older_messages(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<u32> {
    Ok(state.sync.fetch_older(conversation_id).await?)
}

/// Sanitized HTML document for the sandboxed iframe. Remote resources are blocked unless the
/// conversation allows remote images; inline `cid:` images are resolved to data: URIs.
#[tauri::command]
#[specta::specta]
pub async fn get_message_html(state: State<'_, AppState>, message_id: i64) -> CmdResult<HtmlContent> {
    let msg = state
        .db
        .get_message(message_id)?
        .ok_or_else(|| Error::NotFound(format!("message {message_id}")))?;
    let mut html = state
        .db
        .get_message_html(message_id)?
        .ok_or_else(|| Error::NotFound("HTML body".into()))?;
    let allow = state
        .db
        .get_conversation(msg.conversation_id)?
        .map(|c| c.allow_remote_images)
        .unwrap_or(false);
    let mut blocked = 0usize;
    if !allow {
        let (h, n) = crate::mime::block_remote_resources(&html);
        html = h;
        blocked = n;
    }
    // Resolve cid: images.
    for att in state.db.attachments_for_message(message_id)? {
        let Some(cid) = att.content_id.as_deref().map(clean_cid) else { continue };
        if cid.is_empty() || !references_cid(&html, cid) {
            continue;
        }
        if att.size.map_or(false, |s| s as usize > MAX_INLINE_IMAGE_BYTES) {
            continue;
        }
        let client = state.sync.client(&msg.account_id);
        match client.get_attachment(&att.message_gmail_id, &att.gmail_attachment_id).await {
            Ok(bytes) if bytes.len() <= MAX_INLINE_IMAGE_BYTES => {
                // The MIME type comes from the (untrusted) message and is inserted into already
                // sanitized HTML, so only accept a plain image/* token.
                let guessed = crate::mime::build::guess_mime(&att.filename);
                let mime = att
                    .mime_type
                    .as_deref()
                    .and_then(crate::mime::build::safe_mime)
                    .unwrap_or(&guessed)
                    .to_ascii_lowercase();
                if !mime.starts_with("image/") {
                    continue;
                }
                let uri = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
                html = replace_cid(&html, cid, &uri);
            }
            Ok(_) => {}
            Err(e) => log::warn!("cid fetch failed: {e}"),
        }
    }
    Ok(HtmlContent { html: wrap_html_document(&html, allow), blocked_remote: blocked as i64 })
}

#[tauri::command]
#[specta::specta]
pub async fn mark_read(state: State<'_, AppState>, message_ids: Vec<i64>) -> CmdResult<()> {
    Ok(state.sync.mark_read(&message_ids).await?)
}

/// Mark all unread messages of the conversation read (locally and in Gmail).
#[tauri::command]
#[specta::specta]
pub async fn mark_conversation_read(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<()> {
    Ok(state.sync.mark_conversation_read(conversation_id).await?)
}

/// Move messages to the Gmail trash and remove them locally.
#[tauri::command]
#[specta::specta]
pub async fn trash_messages(state: State<'_, AppState>, message_ids: Vec<i64>) -> CmdResult<()> {
    Ok(state.sync.trash_messages(&message_ids).await?)
}

/// Move every (locally synced) message of the conversation to the Gmail trash.
#[tauri::command]
#[specta::specta]
pub async fn trash_conversation(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<()> {
    Ok(state.sync.trash_conversation(conversation_id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn set_muted(app: AppHandle, state: State<'_, AppState>, conversation_id: i64, muted: bool) -> CmdResult<()> {
    state.db.set_muted(conversation_id, muted)?;
    if let Some(c) = state.db.get_conversation(conversation_id)? {
        let _ = ConversationsChangedEvent { account_id: c.account_id }.emit(&app);
    }
    state.sync.refresh_badge();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn set_allow_remote_images(state: State<'_, AppState>, conversation_id: i64, allow: bool) -> CmdResult<()> {
    Ok(state.db.set_allow_remote_images(conversation_id, allow)?)
}

// ---------- attachments ----------

async fn download_attachment(state: &AppState, attachment_id: i64) -> Result<(crate::db::AttachmentRow, Vec<u8>), Error> {
    let att = state
        .db
        .get_attachment(attachment_id)?
        .ok_or_else(|| Error::NotFound(format!("attachment {attachment_id}")))?;
    let bytes = state
        .sync
        .client(&att.account_id)
        .get_attachment(&att.message_gmail_id, &att.gmail_attachment_id)
        .await?;
    Ok((att, bytes))
}

/// Download to the temp dir and open with the default app.
#[tauri::command]
#[specta::specta]
pub async fn open_attachment(app: AppHandle, state: State<'_, AppState>, attachment_id: i64) -> CmdResult<()> {
    let (att, bytes) = download_attachment(&state, attachment_id).await?;
    let dir = crate::paths::temp_attachment_dir().join(format!("{}-{:032x}", att.id, rand::random::<u128>()));
    crate::paths::ensure_private_dir(&crate::paths::temp_attachment_dir()).map_err(Error::from)?;
    crate::paths::ensure_private_dir(&dir).map_err(Error::from)?;
    let path = dir.join(sanitize_filename(&att.filename));
    write_attachment(&path, &bytes)?;
    app.opener()
        .open_path(path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| Error::Other(e.to_string()))?;
    Ok(())
}

/// Download and write to `dest_path` (chosen by the frontend via the save dialog).
#[tauri::command]
#[specta::specta]
pub async fn save_attachment(state: State<'_, AppState>, attachment_id: i64, dest_path: String) -> CmdResult<()> {
    let (_, bytes) = download_attachment(&state, attachment_id).await?;
    write_attachment(Path::new(&dest_path), &bytes)?;
    Ok(())
}

/// Size of local files (for the 25 MB check in the composer).
#[tauri::command]
#[specta::specta]
pub async fn file_sizes(paths: Vec<String>) -> CmdResult<Vec<i64>> {
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        out.push(std::fs::metadata(&p).map_err(Error::from)?.len() as i64);
    }
    Ok(out)
}

// ---------- search ----------

#[tauri::command]
#[specta::specta]
pub async fn search_messages(state: State<'_, AppState>, query: SearchQuery) -> CmdResult<Vec<SearchHit>> {
    Ok(state.db.search(&query)?)
}

// ---------- sending ----------

#[tauri::command]
#[specta::specta]
pub async fn send_message(state: State<'_, AppState>, request: SendRequest) -> CmdResult<SendTicket> {
    Ok(state.sender.enqueue(request)?)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_send(state: State<'_, AppState>, pending_id: String) -> CmdResult<bool> {
    Ok(state.sender.cancel(&pending_id))
}

/// Reply defaults for a conversation: recipient and "Re: <subject>".
#[tauri::command]
#[specta::specta]
pub async fn get_reply_context(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<ReplyContext> {
    let conv = state
        .db
        .get_conversation(conversation_id)?
        .ok_or_else(|| Error::NotFound(format!("conversation {conversation_id}")))?;
    let target = state.db.reply_target(conversation_id)?;
    let subject = reply_subject(target.as_ref().and_then(|t| t.subject.as_deref()));
    Ok(ReplyContext { to: vec![conv.peer_email], subject })
}

#[tauri::command]
#[specta::specta]
pub async fn save_draft(state: State<'_, AppState>, conversation_id: i64, content_json: String) -> CmdResult<()> {
    Ok(state.db.save_draft(conversation_id, &content_json)?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_draft(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<Option<Draft>> {
    Ok(state.db.get_draft(conversation_id)?)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_draft(state: State<'_, AppState>, conversation_id: i64) -> CmdResult<()> {
    Ok(state.db.delete_draft(conversation_id)?)
}

// ---------- settings / sync / misc ----------

#[tauri::command]
#[specta::specta]
pub async fn get_settings(state: State<'_, AppState>) -> CmdResult<Settings> {
    Ok(state.db.get_settings()?)
}

/// Save settings; refreshes badge and emits ConversationsChangedEvent for all accounts.
#[tauri::command]
#[specta::specta]
pub async fn update_settings(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> CmdResult<()> {
    state.db.save_settings(&settings)?;
    state.sync.refresh_badge();
    for a in state.db.list_accounts()? {
        let _ = ConversationsChangedEvent { account_id: a.id }.emit(&app);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn get_sync_status(state: State<'_, AppState>) -> CmdResult<Vec<SyncStatus>> {
    Ok(state.sync.statuses())
}

#[tauri::command]
#[specta::specta]
pub async fn sync_now(state: State<'_, AppState>) -> CmdResult<()> {
    state.sync.trigger_now();
    Ok(())
}

/// Detect a newer `brew` installed version than the running app (re-install banner).
#[tauri::command]
#[specta::specta]
pub async fn check_app_update() -> CmdResult<Option<AppUpdateInfo>> {
    let installed = tokio::task::spawn_blocking(brew_installed_version).await.ok().flatten();
    let running = env!("CARGO_PKG_VERSION");
    Ok(installed.filter(|v| version_gt(v, running)).map(|v| AppUpdateInfo {
        running_version: running.to_string(),
        installed_version: v,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarantine_failure_preserves_existing_file() {
        let dir = std::env::temp_dir().join(format!("qivmi-quarantine-failure-{:032x}", rand::random::<u128>()));
        crate::paths::ensure_private_dir(&dir).unwrap();
        let path = dir.join("existing.txt");
        std::fs::write(&path, b"original").unwrap();
        let result = write_attachment_with(&path, b"untrusted", |_| Err(Error::Other("quarantine failed".into())));
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        let new_path = dir.join("new.txt");
        assert!(write_attachment_with(&new_path, b"untrusted", |_| Err(Error::Other("quarantine failed".into()))).is_err());
        assert!(std::fs::read(&new_path).unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn attachment_has_quarantine_and_private_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("qivmi-quarantine-{:032x}", rand::random::<u128>()));
        crate::paths::ensure_private_dir(&dir).unwrap();
        let path = dir.join("test.txt");
        write_attachment(&path, b"test attachment").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let attr = std::process::Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(&path).output().unwrap();
        assert!(attr.status.success());
        assert!(String::from_utf8(attr.stdout).unwrap().starts_with("0083;"));
        assert_eq!(std::fs::read(&path).unwrap(), b"test attachment");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reply_subjects() {
        assert_eq!(reply_subject(Some("Hello")), "Re: Hello");
        assert_eq!(reply_subject(Some("Re: Hello")), "Re: Hello");
        assert_eq!(reply_subject(Some("RE: Hello")), "RE: Hello");
        assert_eq!(reply_subject(Some("Re：件名")), "Re：件名");
        assert_eq!(reply_subject(Some("Fwd: x")), "Re: Fwd: x");
        assert_eq!(reply_subject(None), "Re:");
    }

    #[test]
    fn versions() {
        assert!(version_gt("0.2.0", "0.1.9"));
        assert!(version_gt("0.10.0", "0.9.0"));
        assert!(!version_gt("0.1.0", "0.1.0"));
        assert!(version_gt("1.0.0.1", "1.0"));
        assert!(!version_gt("0.1", "0.1.0"));
    }

    #[test]
    fn plist() {
        let p = "<dict><key>CFBundleVersion</key><string>5</string>\n<key>CFBundleShortVersionString</key>\n\t<string>1.2.3</string></dict>";
        assert_eq!(plist_short_version(p).as_deref(), Some("1.2.3"));
        assert_eq!(plist_short_version("<dict></dict>"), None);
    }

    #[test]
    fn cid() {
        let html = r#"<img src="cid:a1"><img src="cid:a10"><div style="background:url(cid:a1)">"#;
        assert!(references_cid(html, "a1"));
        assert!(!references_cid("<img src=\"cid:a10\">", "a1"));
        let out = replace_cid(html, "a1", "data:x");
        assert_eq!(out, r#"<img src="data:x"><img src="cid:a10"><div style="background:url(data:x)">"#);
        assert_eq!(clean_cid("<a@b>"), "a@b");
    }

    #[test]
    fn misc() {
        assert!(is_client_secret_name("client_secret_123.json"));
        assert!(!is_client_secret_name("passwd"));
        assert!(!is_client_secret_name("client_secret.txt"));
        assert_eq!(sanitize_filename("../a/b:c.txt"), "_a_b_c.txt");
        assert_eq!(sanitize_filename(""), "attachment");
        assert!(wrap_html_document("x", false).contains("img-src data:;"));
        assert!(wrap_html_document("x", true).contains("https: http:"));
    }
}
