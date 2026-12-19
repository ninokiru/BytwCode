mod agent;
mod agents;
mod commands;
mod compact;
mod mcp;
mod models;
mod project;
mod providers;
mod store;
mod tools;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, atomic::AtomicBool};

pub struct AppState {
    pub pending: Mutex<HashMap<String, models::PendingPermission>>,
    pub cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl AppState {
    pub fn new() -> Self {
        AppState {
            pending: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Arc::new(AppState::new()))
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::save_settings,
            commands::list_sessions,
            commands::get_session,
            commands::create_session,
            commands::delete_session,
            commands::rename_session,
            commands::set_session_cwd,
            commands::send_message,
            commands::cancel_turn,
            commands::respond_permission,
            commands::list_agents,
            commands::pick_folder,
            commands::list_commands,
            commands::suggest_files,
            commands::compact_session,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
