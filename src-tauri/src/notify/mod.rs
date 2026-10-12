//! macOS notifications and Dock badge.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_specta::Event;

use crate::events::OpenConversationEvent;

/// Window within which a window-focus is attributed to a notification click.
const CLICK_WINDOW: Duration = Duration::from_secs(10);

static LAST: Mutex<Option<(String, i64, Instant)>> = Mutex::new(None);

fn truncate_chars(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// Notification body: "subject — snippet", truncated.
pub fn build_body(subject: &str, snippet: &str) -> String {
    let subject = subject.trim();
    let snippet = snippet.trim();
    let body = match (subject.is_empty(), snippet.is_empty()) {
        (true, true) => String::new(),
        (false, true) => subject.to_string(),
        (true, false) => snippet.to_string(),
        (false, false) => format!("{subject} — {snippet}"),
    };
    truncate_chars(&body, 120)
}

/// Show a notification for new mail. Remembers (account_id, conversation_id) so that if the
/// user activates the app shortly after (notification click focuses the app on macOS), the UI
/// is asked to open that conversation via `OpenConversationEvent`.
pub fn notify_new_mail(app: &AppHandle, account_id: &str, conversation_id: i64, title: &str, subject: &str, snippet: &str) {
    let res = app
        .notification()
        .builder()
        .title(truncate_chars(title, 60))
        .body(build_body(subject, snippet))
        .show();
    match res {
        Ok(()) => {
            if let Ok(mut g) = LAST.lock() {
                *g = Some((account_id.to_string(), conversation_id, Instant::now()));
            }
        }
        Err(e) => log::warn!("notification failed: {e}"),
    }
}

/// Called when the main window gains focus; emits OpenConversationEvent for a recent
/// notification (within 10 s) if any.
pub fn on_window_focused(app: &AppHandle) {
    let taken = LAST.lock().ok().and_then(|mut g| g.take());
    if let Some((account_id, conversation_id, at)) = taken {
        if at.elapsed() <= CLICK_WINDOW {
            let _ = OpenConversationEvent { account_id, conversation_id }.emit(app);
        }
    }
}

/// Set Dock badge (0 clears it).
pub fn set_badge(app: &AppHandle, count: i64) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_badge_count(if count > 0 { Some(count) } else { None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_format() {
        assert_eq!(build_body("Hi", "there"), "Hi — there");
        assert_eq!(build_body("", "there"), "there");
        assert_eq!(build_body("Hi", ""), "Hi");
        assert!(build_body(&"あ".repeat(500), "x").chars().count() <= 121);
    }
}
