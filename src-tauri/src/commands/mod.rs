//! Tauri IPC endpoints. Read-oriented by design: the only inputs are a
//! public address and period filters. No write paths exist.

use crate::config::AppConfig;
use crate::provider::HeliusProvider;

/// Shared application state. If config loading failed (e.g. no
/// HELIUS_API_KEY), the app still opens and commands fail per-call with
/// the actionable error — degrade to a visible state, never crash-loop.
pub struct AppState {
    pub provider: Option<HeliusProvider>,
    pub config_error: Option<String>,
}

impl AppState {
    pub fn new() -> Self {
        match AppConfig::from_env() {
            Ok(cfg) => Self {
                provider: Some(HeliusProvider::new(cfg)),
                config_error: None,
            },
            Err(e) => Self {
                provider: None,
                config_error: Some(e.to_string()),
            },
        }
    }

    pub fn provider(&self) -> Result<&HeliusProvider, String> {
        self.provider
            .as_ref()
            .ok_or_else(|| self.config_error.clone().unwrap_or_else(|| "not configured".into()))
    }
}

#[tauri::command]
pub async fn ping() -> Result<String, String> {
    Ok("pong".to_string())
}

#[tauri::command]
pub async fn validate_address(address: String) -> Result<bool, String> {
    // Pure local check — no provider needed.
    HeliusProvider::validate_address(&address)
        .map(|_| true)
        .map_err(|e| e.to_string())
}

// Phase 1 completion adds: generate_statement(address, period) composing
// provider pagination + decode + ledger + statement/export over IPC.
