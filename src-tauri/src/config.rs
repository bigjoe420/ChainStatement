use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Runtime configuration. Secrets come from `.env` / the process
/// environment, never from source. Endpoints are fixed by spec.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub helius_api_key: String,
    pub rpc_base: String,
    pub enhanced_tx_base: String,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("HELIUS_API_KEY is not set — copy .env.example to .env and add your key")]
    MissingApiKey,
}

impl AppConfig {
    /// Load from environment. Call once at startup, share via Tauri state.
    pub fn from_env() -> Result<Self, ConfigError> {
        // Load .env if present; failure is fine (production may use real env).
        let _ = dotenv_load();
        let helius_api_key = std::env::var("HELIUS_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "your-helius-api-key-here")
            .ok_or(ConfigError::MissingApiKey)?;
        Ok(Self {
            helius_api_key,
            rpc_base: "https://mainnet.helius-rpc.com/".to_string(),
            enhanced_tx_base: "https://api.helius.xyz/v0/".to_string(),
        })
    }

    pub fn rpc_url(&self) -> String {
        format!("{}?api-key={}", self.rpc_base, self.helius_api_key)
    }

    pub fn enhanced_tx_url(&self) -> String {
        format!("{}transactions?api-key={}", self.enhanced_tx_base, self.helius_api_key)
    }
}

/// Minimal .env loader (KEY=VALUE lines) so we avoid pulling in a
/// dependency just for dev ergonomics.
fn dotenv_load() -> std::io::Result<()> {
    let Ok(mut dir) = std::env::current_dir() else {
        return Ok(());
    };
    loop {
        let candidate = dir.join(".env");
        if candidate.is_file() {
            if let Ok(contents) = std::fs::read_to_string(&candidate) {
                for line in contents.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    if let Some((k, v)) = line.split_once('=') {
                        let k = k.trim();
                        if std::env::var_os(k).is_none() {
                            std::env::set_var(k, v.trim());
                        }
                    }
                }
            }
            return Ok(());
        }
        if !dir.pop() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_key_is_a_clear_error() {
        // Can't touch the real process env safely in parallel tests; assert
        // the error string is actionable.
        let err = ConfigError::MissingApiKey.to_string();
        assert!(err.contains(".env"), "error should point at .env: {err}");
    }
}
