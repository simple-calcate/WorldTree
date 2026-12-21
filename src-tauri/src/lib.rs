pub mod commands;
pub mod sanitize;

use commands::{AppState, AppStateCore};
use std::sync::Arc;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            let default_export_dir = app
                .path()
                .document_dir()
                .unwrap_or_else(|_| app_data_dir.clone())
                .join("WorldTreeExports");

            let core = AppStateCore::open(app_data_dir, default_export_dir)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            app.manage(AppState(Arc::new(core)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::load_workspace_state,
            commands::set_workspace_dir,
            commands::save_concept_card,
            commands::save_logic_card,
            commands::delete_concept_card,
            commands::delete_logic_card,
            commands::claim_redlink,
            commands::diff_card_draft,
            commands::revert_draft,
            commands::revert_all_drafts,
            commands::reset_to_seed,
            commands::import_corpus_dir,
            commands::import_markdown_files,
            commands::export_corpus_dir,
            commands::export_jsonl_bundle,
            commands::save_repo_config,
            commands::sync_upstream_corpus,
            commands::github_device_code_start,
            commands::github_device_code_poll,
            commands::gitee_oauth_authorize_url,
            commands::exchange_gitee_oauth_code,
            commands::submit_pr,
            commands::refresh_contribution_statuses,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WorldTree Tauri application");
}
