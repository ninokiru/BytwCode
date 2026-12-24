use tauri::Manager;

mod agent;
mod agents;
mod capabilities;
mod index;
mod lsp;
mod checkpoint;
mod commands;
mod orchestrator;
mod permission;
mod context;
mod compact;
mod git;
mod events;
mod exec;
mod jobs;
mod locks;
mod loop_core;
mod journal;
pub mod mcp_server;
mod mcp;
mod models;
mod project;
mod providers;
mod router;
mod secrets;
mod shell;
mod search;
mod store;
mod subagent;
mod terminal;
mod tools;
mod updater;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, atomic::AtomicBool};

pub struct AppState {
    pub pending: Mutex<HashMap<String, models::PendingPermission>>,
    pub cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Sessions with a live agent turn — checkpoint restore refuses these so
    /// the filesystem never desyncs from an in-flight run.
    pub busy_sessions: Mutex<std::collections::HashSet<String>>,
    /// Cross-session file claims: canonical path → session id. A mutating
    /// tool refuses paths held by a different live session (conflict
    /// detection for parallel agents on one workspace).
    pub file_locks: Mutex<HashMap<String, String>>,
    /// Inbound user messages submitted while a turn is already running on a
    /// session. Drained by the live turn loop before each model call so
    /// concurrent saves can never overwrite each other.
    pub pending_messages: Mutex<HashMap<String, Vec<models::Message>>>,
    /// Open `ask_user` questions: id → oneshot sender for the human answer.
    pub pending_questions: Mutex<HashMap<String, tokio::sync::oneshot::Sender<String>>>,
    /// Per-session repeat guard counters: session → (tool+input signature) → count.
    pub tool_repeats: Mutex<HashMap<String, HashMap<String, u32>>>,
    /// Background shell jobs (bash_bg / job_* tools), keyed by job id.
    pub jobs: crate::jobs::Registry,
    /// Agent orchestrator: session → task id → state (background subagents
    /// with dependency tracking).
    pub orchestrator: Mutex<HashMap<String, HashMap<String, crate::orchestrator::TaskState>>>,
    /// Integrated terminal PTY sessions, keyed by terminal id.
    pub terminals: crate::terminal::TerminalMap,
    /// LSP language-server processes, keyed by language id.
    pub lsp: Mutex<crate::lsp::LspManager>,
}

impl AppState {
    pub fn new() -> Self {
        AppState {
            pending: Mutex::new(HashMap::new()),
            cancels: Mutex::new(HashMap::new()),
            busy_sessions: Mutex::new(std::collections::HashSet::new()),
            file_locks: Mutex::new(HashMap::new()),
            pending_messages: Mutex::new(HashMap::new()),
            pending_questions: Mutex::new(HashMap::new()),
            tool_repeats: Mutex::new(HashMap::new()),
            jobs: std::sync::Arc::new(Mutex::new(HashMap::new())),
            orchestrator: Mutex::new(HashMap::new()),
            terminals: std::sync::Arc::new(Mutex::new(HashMap::new())),
            lsp: Mutex::new(crate::lsp::LspManager::default()),
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
            .plugin(tauri_plugin_notification::init())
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
            commands::revoke_grant,
            commands::list_agents,
            commands::pick_folder,
            commands::pick_files,
            commands::respond_question,
            commands::check_env_credentials,
            commands::list_commands,
            commands::suggest_files,
            commands::read_workspace_file,
            commands::compact_session,
            commands::list_checkpoints,
            commands::restore_checkpoint,
            commands::git_status,
            commands::git_diff,
            commands::git_log,
            commands::git_commit,
            commands::git_branch,
            commands::git_create_branch,
            commands::git_is_repo,
            commands::test_provider,
            commands::fetch_models,
            commands::resume_turn,
            commands::hide_session,
            commands::export_session,
            commands::terminal_create,
            commands::terminal_write,
            commands::terminal_resize,
            commands::terminal_close,
            commands::add_project,
            commands::remove_project,
            commands::switch_project,
            commands::eval_run,
            commands::eval_compare,
            commands::read_audit_log,
            commands::model_caps,
            commands::task_list_for_session,
            updater::check_update,
            updater::download_and_install_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    crate::terminal::close_all(&state.terminals);
                    crate::lsp::close_all(&state.lsp);
                }
            }
        });
}
