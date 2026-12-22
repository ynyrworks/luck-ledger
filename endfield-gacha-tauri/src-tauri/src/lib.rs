mod api;
mod commands;
mod db;
mod logparser;
mod statistics;

use commands::Db;
use std::sync::Arc;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::init();

    let database = Arc::new(db::Database::open().expect("Failed to open database"));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .manage(database as Db)
        .invoke_handler(tauri::generate_handler![
            commands::detect_token,
            commands::scan_log_path,
            commands::diagnose_log,
            commands::wait_for_token,
            commands::sync_gacha,
            commands::get_pulls,
            commands::get_statistics,
            commands::list_accounts,
            commands::delete_account,
            commands::export_csv,
            commands::export_json,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
