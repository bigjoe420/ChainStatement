use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;
use thiserror::Error;
use tracing::warn;

use super::types::*;
use super::AllowedMethod;
use crate::config::AppConfig;

const MAX_RETRIES: u32 = 4;
const PAGE_LIMIT: u32 = 1000; // max page size accepted by getTransactionsForAddress
const DECODE_BATCH: usize = 100; // Enhanced Transactions accepts up to 100 sigs per call

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("HTTP error from {endpoint}: {status}")]
    Http {
        endpoint: String,
        status: reqwest::StatusCode,
    },
    #[error("RPC error {code}: {message}")]
    Rpc { code: i64, message: String },
    #[error("request failed: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("invalid Solana address: {0}")]
    InvalidAddress(String),
    #[error("pagination token looped — aborting after {0} pages")]
    PaginationLoop(u32),
}

/// The ONLY Helius boundary. One client covers the Enhanced Transactions
/// decode endpoint, `getTransactionsForAddress` pagination, and DAS
/// metadata. Callers must go through here; nothing else in the crate
/// performs network I/O to Helius.
pub struct HeliusProvider {
    client: Client,
    config: AppConfig,
}

impl HeliusProvider {
    pub fn new(config: AppConfig) -> Self {
        Self {
            client: Client::new(),
            config,
        }
    }

    /// Validate that `address` is plausible base58 in the 32–44 char range.
    /// This is a sanity gate, not cryptographic proof of a funded account.
    pub fn validate_address(address: &str) -> Result<(), ProviderError> {
        let trimmed = address.trim();
        if trimmed.len() < 32 || trimmed.len() > 44 {
            return Err(ProviderError::InvalidAddress(
                "address must be 32–44 base58 characters".into(),
            ));
        }
        bs58::decode(trimmed)
            .into_vec()
            .map_err(|_| ProviderError::InvalidAddress("not valid base58".into()))?;
        Ok(())
    }

    /// Fetch the full transaction history for an address inside a
    /// `[before, until]` time window (unix seconds, inclusive), following
    /// pagination tokens until exhausted.
    pub async fn get_transactions_for_address(
        &self,
        address: &str,
        before: Option<i64>,
        until: Option<i64>,
    ) -> Result<Vec<AddressTransactionItem>, ProviderError> {
        Self::validate_address(address)?;
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;

        for page in 0..MAX_RETRIES * 50 {
            let mut options = json!({
                "transactionDetails": "signatures",
                "limit": PAGE_LIMIT,
            });
            // Time slicing goes through filters.blockTime (unix seconds),
            // NOT beforeTime/untilTime — those names are rejected.
            if before.is_some() || until.is_some() {
                let mut range = serde_json::Map::new();
                if let Some(u) = until {
                    range.insert("gt".into(), u.into());
                }
                if let Some(b) = before {
                    range.insert("lt".into(), b.into());
                }
                options["filters"] = json!({ "blockTime": range });
            }
            if let Some(tok) = &page_token {
                options["paginationToken"] = tok.clone().into();
            }

            let resp: Value = self
                .rpc_call(
                    AllowedMethod::GetTransactionsForAddress,
                    json!([address, options]),
                )
                .await?;

            // result.data is the page; result.paginationToken (sibling)
            // is the cursor.
            let items: Vec<AddressTransactionItem> =
                serde_json::from_value(resp.pointer("/result/data").cloned().unwrap_or(Value::Null))
                    .unwrap_or_default();

            let next = resp
                .pointer("/result/paginationToken")
                .and_then(Value::as_str)
                .map(str::to_string);

            out.extend(items);

            match next {
                Some(tok) if !tok.is_empty() => {
                    page_token = Some(tok);
                }
                _ => return Ok(out),
            }
            if page > MAX_RETRIES * 50 - 2 {
                return Err(ProviderError::PaginationLoop(page));
            }
        }
        Ok(out)
    }

    /// Batch-decode signatures into human-readable transactions via the
    /// Enhanced Transactions API.
    pub async fn decode_transactions(
        &self,
        signatures: &[String],
    ) -> Result<Vec<DecodedTransaction>, ProviderError> {
        let mut out = Vec::new();
        for chunk in signatures.chunks(DECODE_BATCH) {
            let body = json!({ "transactions": chunk });
            let resp: Value = self
                .post_with_retry(&self.config.enhanced_tx_url(), &body)
                .await?;
            let decoded: Vec<DecodedTransaction> =
                serde_json::from_value(resp).unwrap_or_default();
            out.extend(decoded);
        }
        Ok(out)
    }

    /// Fetch metadata (symbol, decimals) for unknown mints via DAS
    /// getAssetBatch. Mints already known are not requested again.
    pub async fn get_asset_batch(
        &self,
        mints: &[String],
    ) -> Result<Vec<DasAsset>, ProviderError> {
        if mints.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for chunk in mints.chunks(100) {
            let resp: Value = self
                .rpc_call(AllowedMethod::GetAssetBatch, json!([{ "ids": chunk }]))
                .await?;
            let assets: Vec<DasAsset> =
                serde_json::from_value(resp.get("result").cloned().unwrap_or(Value::Null))
                    .unwrap_or_default();
            out.extend(assets);
        }
        Ok(out)
    }

    /// Whitelisted JSON-RPC POST. The method must be in `AllowedMethod`;
    /// there is deliberately no generic passthrough.
    async fn rpc_call(&self, method: AllowedMethod, params: Value) -> Result<Value, ProviderError> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": "chainstatement",
            "method": method.as_str(),
            "params": params,
        });
        let mut last_err: Option<ProviderError> = None;

        for attempt in 0..MAX_RETRIES {
            match self.post_once(&self.config.rpc_url(), &body).await {
                Ok(v) => {
                    if let Some(err) = v.get("error") {
                        let code = err.get("code").and_then(Value::as_i64).unwrap_or(-1);
                        let message = err
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown RPC error")
                            .to_string();
                        // Read RPC error payloads — they usually state the fix (L10).
                        return Err(ProviderError::Rpc { code, message });
                    }
                    return Ok(v);
                }
                Err(e) => {
                    warn!(attempt, error = %e, "RPC call failed, backing off");
                    last_err = Some(e);
                    self.backoff(attempt).await;
                }
            }
        }
        Err(last_err.unwrap_or(ProviderError::Rpc {
            code: -1,
            message: "exhausted retries".into(),
        }))
    }

    async fn post_with_retry(&self, url: &str, body: &Value) -> Result<Value, ProviderError> {
        let mut last_err: Option<ProviderError> = None;
        for attempt in 0..MAX_RETRIES {
            match self.post_once(url, body).await {
                Ok(v) => return Ok(v),
                Err(e) => {
                    warn!(attempt, error = %e, "POST failed, backing off");
                    last_err = Some(e);
                    self.backoff(attempt).await;
                }
            }
        }
        Err(last_err.unwrap_or(ProviderError::Rpc {
            code: -1,
            message: "exhausted retries".into(),
        }))
    }

    async fn post_once(&self, url: &str, body: &Value) -> Result<Value, ProviderError> {
        let resp = self.client.post(url).json(body).send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ProviderError::Http {
                endpoint: url.split('?').next().unwrap_or(url).to_string(),
                status,
            });
        }
        Ok(resp.json().await?)
    }

    /// Exponential backoff with jitter — Helius etiquette (metered).
    async fn backoff(&self, attempt: u32) {
        let base = 500u64 * 2u64.pow(attempt.min(4));
        let jitter = fastrand_jitter(base / 2);
        tokio::time::sleep(Duration::from_millis(base + jitter)).await;
    }
}

fn fastrand_jitter(max: u64) -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    nanos % (max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_base58_addresses() {
        // System program — a well-known valid address.
        assert!(HeliusProvider::validate_address(
            "11111111111111111111111111111111"
        )
        .is_ok());
        assert!(HeliusProvider::validate_address("not!base58").is_err());
        assert!(HeliusProvider::validate_address("short").is_err());
    }

    /// Live smoke test: one read-only getSlot through the real provider.
    /// Ignored by default (Helius etiquette); run explicitly with
    /// `cargo test -- --ignored`. Requires HELIUS_API_KEY in `.env`.
    #[tokio::test]
    #[ignore]
    async fn live_get_slot() {
        let cfg = crate::config::AppConfig::from_env().expect("HELIUS_API_KEY in .env");
        let provider = HeliusProvider::new(cfg);
        let resp: serde_json::Value = provider
            .rpc_call(
                AllowedMethod::GetSlot,
                serde_json::json!([]),
            )
            .await
            .expect("getSlot should succeed");
        let slot = resp["result"].as_u64().expect("result should be a slot number");
        assert!(slot > 0);
        println!("live slot: {slot}");
    }
}
