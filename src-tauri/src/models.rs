//! DTOs shared between Rust and the frontend (exported to `src/bindings.ts` via tauri-specta).
//! Timestamps are UNIX milliseconds. i64 values are exported as TS `number`.
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub email: String,
    pub display_name: Option<String>,
    pub needs_reauth: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: i64,
    pub account_id: String,
    pub peer_email: String,
    pub peer_name: Option<String>,
    pub last_message_at: i64,
    pub last_snippet: Option<String>,
    pub unread_count: i64,
    pub is_muted: bool,
    pub allow_remote_images: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConversationQuery {
    /// Partial match against peer name / address.
    pub filter: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub id: i64,
    pub filename: String,
    pub mime_type: Option<String>,
    pub size: Option<i64>,
    /// Set for inline (`cid:`) images.
    pub content_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub id: i64,
    pub gmail_id: String,
    pub thread_id: String,
    pub from_email: String,
    pub from_name: Option<String>,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    /// Display text with quoted part removed. None until the body is fetched (use snippet).
    pub body_text: Option<String>,
    /// Quoted part (collapsed by default in UI).
    pub quoted_text: Option<String>,
    /// True when an HTML version exists ("HTML で表示" button).
    pub has_html: bool,
    /// True when the message has no text/plain part (UI may render HTML by default / show button prominently).
    pub html_only: bool,
    /// 0: body not fetched yet, 1: fetched.
    pub body_state: i64,
    pub date: i64,
    pub is_read: bool,
    pub is_outgoing: bool,
    pub attachments: Vec<AttachmentInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MessageCursor {
    pub date: i64,
    pub id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    /// Ascending by date (oldest first) — ready to render top-to-bottom.
    pub messages: Vec<MessageView>,
    /// More older messages exist in the local DB.
    pub has_more_before: bool,
    /// More newer messages exist in the local DB (only for `get_messages_around`).
    pub has_more_after: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub account_id: String,
    pub text: Option<String>,
    /// Inclusive lower bound (ms).
    pub date_from: Option<i64>,
    /// Exclusive upper bound (ms).
    pub date_to: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub message_id: i64,
    pub conversation_id: i64,
    pub peer_email: String,
    pub peer_name: Option<String>,
    pub subject: Option<String>,
    /// Short excerpt around the hit (plain text).
    pub excerpt: String,
    pub date: i64,
    pub is_outgoing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingAttachment {
    /// Absolute local file path.
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InlineImage {
    /// Content-ID referenced from the HTML as `cid:<content_id>`.
    pub content_id: String,
    pub mime_type: String,
    /// Base64 (standard) encoded image bytes.
    pub data_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SendRequest {
    pub account_id: String,
    /// Set when replying from a conversation (used to pick the reply target).
    pub conversation_id: Option<i64>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub html: String,
    pub text: String,
    pub attachments: Vec<OutgoingAttachment>,
    pub inline_images: Vec<InlineImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SendTicket {
    /// Id used for `cancel_send` and in `SendStatusEvent`.
    pub pending_id: String,
    /// The send is executed after this many ms unless cancelled.
    pub undo_window_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub conversation_id: i64,
    /// Tiptap document JSON (stringified).
    pub content_json: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Gmail categories hidden from the conversation list: "promotions" | "social" | "updates" | "forums".
    pub hidden_categories: Vec<String>,
    pub notifications_enabled: bool,
    pub use_contact_photos: bool,
    pub pubsub_enabled: bool,
    /// "projects/<p>/subscriptions/<s>" when Pub/Sub is enabled.
    pub pubsub_subscription: Option<String>,
    /// "projects/<p>/topics/<t>" when Pub/Sub is enabled.
    pub pubsub_topic: Option<String>,
    pub sidebar_width: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hidden_categories: vec!["promotions".into(), "social".into(), "forums".into()],
            notifications_enabled: true,
            use_contact_photos: false,
            pubsub_enabled: false,
            pubsub_subscription: None,
            pubsub_topic: None,
            sidebar_width: 280,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    /// Client id (shown masked in UI is up to the frontend).
    pub client_id: String,
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    pub client: Option<ClientInfo>,
    pub accounts: Vec<AccountInfo>,
    pub gcloud_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SyncPhase {
    Idle,
    /// Initial sync: listing ids.
    Listing,
    /// Initial sync: fetching metadata (fetched / total).
    Metadata,
    /// Background body fetch.
    Bodies,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub account_id: String,
    pub phase: SyncPhase,
    pub fetched: i64,
    pub total: i64,
    /// True once the newest ~500 messages are available (list is usable).
    pub ready: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub running_version: String,
    pub installed_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HtmlContent {
    /// Full HTML document to put into `<iframe sandbox srcdoc>`.
    pub html: String,
    /// Number of remote resources blocked (show "画像を表示" when > 0).
    pub blocked_remote: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplyContext {
    pub to: Vec<String>,
    pub subject: String,
}
