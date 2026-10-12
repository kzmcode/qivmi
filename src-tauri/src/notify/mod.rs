//! macOS notifications and Dock badge.
use tauri::AppHandle;

/// Show a notification for new mail. Remembers (account_id, conversation_id) so that if the
/// user activates the app shortly after (notification click focuses the app on macOS), the UI
/// is asked to open that conversation via `OpenConversationEvent`.
pub fn notify_new_mail(app: &AppHandle, account_id: &str, conversation_id: i64, title: &str, subject: &str, snippet: &str) {
    let _ = (app, account_id, conversation_id, title, subject, snippet);
    todo!()
}

/// Called when the main window gains focus; emits OpenConversationEvent for a recent
/// notification (within 10 s) if any.
pub fn on_window_focused(app: &AppHandle) {
    let _ = app;
    todo!()
}

/// Set Dock badge (0 clears it).
pub fn set_badge(app: &AppHandle, count: i64) {
    let _ = (app, count);
    todo!()
}
