pub mod commands;
pub mod config;
pub mod demo;
pub mod ledger;
pub mod provider;
pub mod shielded;
pub mod statement;

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "chainstatement=info,tauri=info".into()),
        )
        .init();

    if let Some(err) = commands::AppState::new().config_error {
        tracing::error!("config load failed: {err}");
        eprintln!("ChainStatement config error: {err}");
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(commands::AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::ping,
            commands::validate_address,
            commands::get_balance,
            commands::generate_statement,
            commands::export_statement,
            commands::export_receipt,
            commands::load_demo,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ChainStatement");
}
