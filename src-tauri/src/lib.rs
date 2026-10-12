pub mod auth;
pub mod cli;
pub mod commands;
pub mod db;
pub mod error;
pub mod events;
pub mod gmail;
pub mod mime;
pub mod models;
pub mod notify;
pub mod paths;
pub mod pubsub;
pub mod send;
pub mod state;
pub mod sync;

use std::sync::Arc;

use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Builder};

use crate::state::AppState;

/// tauri-specta builder: single source of truth for commands/events exported to TS.
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::get_setup_status,
            commands::import_client_credentials,
            commands::remove_client_credentials,
            commands::delete_file,
            commands::add_account,
            commands::list_accounts,
            commands::remove_account,
            commands::list_conversations,
            commands::get_conversation,
            commands::get_messages,
            commands::get_messages_after,
            commands::get_messages_around,
            commands::get_messages_by_ids,
            commands::fetch_older_messages,
            commands::get_message_html,
            commands::mark_read,
            commands::set_muted,
            commands::set_allow_remote_images,
            commands::open_attachment,
            commands::save_attachment,
            commands::file_sizes,
            commands::search_messages,
            commands::send_message,
            commands::cancel_send,
            commands::get_reply_context,
            commands::save_draft,
            commands::get_draft,
            commands::delete_draft,
            commands::get_settings,
            commands::update_settings,
            commands::get_sync_status,
            commands::sync_now,
            commands::check_app_update,
        ])
        .events(collect_events![
            events::SyncStatusEvent,
            events::ConversationsChangedEvent,
            events::MessagesChangedEvent,
            events::AccountsChangedEvent,
            events::OpenConversationEvent,
            events::SendStatusEvent,
        ])
}

/// Write `src/bindings.ts` (run via `cargo test export_bindings`).
pub fn export_bindings(path: &str) {
    specta_builder()
        .export(
            specta_typescript::Typescript::default()
                .bigint(specta_typescript::BigIntExportBehavior::Number)
                .header("// @ts-nocheck\n/* eslint-disable */"),
            path,
        )
        .expect("failed to export typescript bindings");
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("quiv/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .expect("http client")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Folder {
                    path: paths::log_dir(),
                    file_name: Some("quiv".into()),
                }))
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(7))
                .max_file_size(5_000_000)
                .level(log::LevelFilter::Info)
                .build(),
        )
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            let handle = app.handle().clone();

            std::fs::create_dir_all(paths::data_dir())?;
            let db = Arc::new(db::Db::open(&paths::db_path())?);
            let http = http_client();
            let auth = Arc::new(auth::AuthManager::new(http.clone()));
            let sync = sync::SyncManager::new(handle.clone(), db.clone(), auth.clone(), http.clone());
            let sender = send::Sender::new(handle.clone(), db.clone(), sync.clone());
            app.manage(AppState { db, auth, http, sync: sync.clone(), sender });
            // TODO(integration): enable once SyncManager::set_online_hook exists.
            // {
            //     let s = app.state::<AppState>().sender.clone();
            //     sync.set_online_hook(Box::new(move || {
            //         let s = s.clone();
            //         tauri::async_runtime::spawn(async move {
            //             let _ = s.flush_outbox().await;
            //         });
            //     }));
            // }
            sync.start();
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(focused) = event {
                let app = window.app_handle();
                if let Some(state) = app.try_state::<AppState>() {
                    state.sync.set_window_focused(*focused);
                }
                if *focused {
                    notify::on_window_focused(app);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building quiv")
        .run(|_app, event| {
            if let tauri::RunEvent::Exit = event {
                let _ = std::fs::remove_dir_all(paths::temp_attachment_dir());
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_bindings() {
        super::export_bindings("../src/bindings.ts");
    }
}
