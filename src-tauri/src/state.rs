use std::sync::Arc;

use crate::auth::AuthManager;
use crate::db::Db;
use crate::send::Sender;
use crate::sync::SyncManager;

/// Managed Tauri state.
pub struct AppState {
    pub db: Arc<Db>,
    pub auth: Arc<AuthManager>,
    pub http: reqwest::Client,
    pub sync: Arc<SyncManager>,
    pub sender: Arc<Sender>,
}
