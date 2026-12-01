pub mod commands;
pub mod config;
pub mod demo;
pub mod ledger;
pub mod provider;
pub mod shielded;
pub mod statement;
pub mod utxo_integrity;
pub mod watchlist;

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "chainstatement=info,tauri=info".into()),
        )
        .init();

    let state = commands::AppState::new();
    if let Some(err) = &state.config_error {
        tracing::error!(%err, "config load failed");
        eprintln!("ChainStatement config error: {err}");
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::ping,
            commands::get_network_info,
            commands::validate_address,
            commands::get_balance,
            commands::generate_statement,
            commands::export_statement,
            commands::diff_periods,
            commands::watch_list,
            commands::watch_add,
            commands::watch_remove,
            commands::watch_check,
            commands::export_receipt,
            commands::load_demo,
            commands::import_viewing_key,
            commands::clear_viewing_key,
            commands::decrypt_tx,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ChainStatement");
}
