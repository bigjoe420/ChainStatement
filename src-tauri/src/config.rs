use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Runtime configuration. Secrets come from `.env` / the process
/// environment, never from source. Endpoints are fixed by spec.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub helius_api_key: String,
    pub rpc_base: String,
    pub enhanced_tx_base: String,
    /// On-disk cache root for decoded transactions and DAS asset metadata.
    /// Signature/mint-keyed chain data is immutable, so cache entries are
    /// never invalidated — they exist to stop re-billing metered decode
    /// calls for data we already paid for (see PROGRESS 2026-11-28 token
    /// burn). Never in the repo; default is the OS app-data area.
    #[serde(default)]
    pub cache_dir: std::path::PathBuf,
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
            rpc_base: rpc_base_from(std::env::var("CHAIN_RPC_BASE").ok().as_deref()),
            enhanced_tx_base: "https://api.helius.xyz/v0/".to_string(),
            cache_dir: cache_dir_from_env(),
        })
    }

    pub fn rpc_url(&self) -> String {
        format!("{}?api-key={}", self.rpc_base, self.helius_api_key)
    }

    /// Privacy Rings (SPR) methods live under a path prefix, NOT the JSON-RPC
    /// root: POST {rpc_base}v1/spr/<method>?api-key=... with a JSON-RPC body
    /// whose `method` MUST match the path (verified raw 2026-11-30 — a
    /// mismatched method returns -32601 "the method does not match the
    /// request path"). These endpoints are read-only; the whitelist gate in
    /// `AllowedMethod` is what makes them reachable at all.
    pub fn spr_url(&self, method: &str) -> String {
        format!("{}v1/spr/{}?api-key={}", self.rpc_base, method, self.helius_api_key)
    }

    pub fn enhanced_tx_url(&self) -> String {
        format!("{}transactions?api-key={}", self.enhanced_tx_base, self.helius_api_key)
    }
}

/// Cache root: explicit `CHAIN_CACHE_DIR` wins; otherwise the OS
/// RPC base: `CHAIN_RPC_BASE` wins (devnet testing — the same binary must
/// be able to point at devnet without a rebuild); defaults to mainnet-beta.
/// Pure helper so the override rule is unit-testable without touching the
/// process env.
pub(crate) fn rpc_base_from(override_value: Option<&str>) -> String {
    match override_value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(base) => {
            let mut base = base.to_string();
            if !base.ends_with('/') {
                base.push('/');
            }
            base
        }
        None => "https://mainnet.helius-rpc.com/".to_string(),
    }
}

/// Human cluster label for the configured RPC base — drives the UI's
/// network pill. `helius-rpc.com` hosts are labelled by subdomain; an
/// unrecognized base is shown verbatim rather than guessed.
pub(crate) fn network_label(rpc_base: &str) -> String {
    let host = rpc_base
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or(rpc_base);
    match host.split('.').next() {
        Some("mainnet") => "Mainnet-beta".to_string(),
        Some("devnet") => "Devnet".to_string(),
        _ => host.to_string(),
    }
}

/// Cache root: explicit `CHAIN_CACHE_DIR` wins; otherwise the OS
/// app-data area (%APPDATA% on Windows), falling back to the temp dir.
fn cache_dir_from_env() -> std::path::PathBuf {
    if let Ok(d) = std::env::var("CHAIN_CACHE_DIR") {
        let d = d.trim();
        if !d.is_empty() {
            return std::path::PathBuf::from(d);
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let appdata = appdata.trim();
        if !appdata.is_empty() {
            return std::path::PathBuf::from(appdata).join("ChainStatement").join("cache");
        }
    }
    std::env::temp_dir().join("chainstatement-cache")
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

    #[test]
    fn rpc_base_override_rules() {
        // Default: mainnet-beta, trailing slash.
        assert_eq!(rpc_base_from(None), "https://mainnet.helius-rpc.com/");
        assert_eq!(rpc_base_from(Some("")), "https://mainnet.helius-rpc.com/");
        assert_eq!(rpc_base_from(Some("   ")), "https://mainnet.helius-rpc.com/");
        // Override wins, trailing slash normalized.
        assert_eq!(
            rpc_base_from(Some("https://devnet.helius-rpc.com")),
            "https://devnet.helius-rpc.com/"
        );
        assert_eq!(
            rpc_base_from(Some("https://devnet.helius-rpc.com/")),
            "https://devnet.helius-rpc.com/"
        );
    }

    #[test]
    fn network_label_derives_from_rpc_base() {
        assert_eq!(network_label("https://mainnet.helius-rpc.com/"), "Mainnet-beta");
        assert_eq!(network_label("https://devnet.helius-rpc.com/"), "Devnet");
        // Unknown host shown verbatim, never guessed.
        assert_eq!(network_label("https://rpc.example.com/"), "rpc.example.com");
    }
}
