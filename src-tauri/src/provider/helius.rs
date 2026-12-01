use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;
use thiserror::Error;
use tracing::{info, warn};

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

    /// App-data cache dir — where the signature cache and the M4.2
    /// watchlist file live. Never the repo.
    pub fn cache_dir(&self) -> &std::path::Path {
        &self.config.cache_dir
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

            // Metered-endpoint observability: an unbounded hot-wallet
            // history can page for a long time — make that visible.
            info!(
                page,
                total = out.len(),
                has_more = next.as_deref().map(|t| !t.is_empty()).unwrap_or(false),
                "history page fetched"
            );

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
    ///
    /// Metered-burn guard: every decoded tx is written to the on-disk
    /// signature cache (chain data is immutable — a signature's decode
    /// never changes), so repeat lookups never re-bill the same
    /// signature. Only cache misses hit the API.
    pub async fn decode_transactions(
        &self,
        signatures: &[String],
    ) -> Result<Vec<DecodedTransaction>, ProviderError> {
        let cache = &self.config.cache_dir;

        // Split into cache hits and misses, preserving request order.
        let mut fetched: std::collections::HashMap<String, DecodedTransaction> =
            std::collections::HashMap::new();
        let mut missing: Vec<String> = Vec::new();
        for sig in signatures {
            match cache_read::<DecodedTransaction>(cache, "decode", sig) {
                Some(tx) => {
                    fetched.insert(sig.clone(), tx);
                }
                None => missing.push(sig.clone()),
            }
        }

        if missing.is_empty() {
            info!(
                cached = signatures.len(),
                "decode cache: full hit — zero metered decode calls"
            );
        } else {
            info!(
                cached = signatures.len() - missing.len(),
                to_fetch = missing.len(),
                "decode cache: partial hit"
            );
        }
        for chunk in missing.chunks(DECODE_BATCH) {
            let body = json!({ "transactions": chunk });
            let resp: Value = self
                .post_with_retry(&self.config.enhanced_tx_url(), &body)
                .await?;
            let decoded: Vec<DecodedTransaction> =
                serde_json::from_value(resp).unwrap_or_default();
            for tx in &decoded {
                cache_write(cache, "decode", &tx.signature, tx, DECODE_CACHE_CAP);
            }
            for tx in decoded {
                fetched.insert(tx.signature.clone(), tx);
            }
        }

        // Assemble in request order; signatures the API didn't decode
        // (failed txs) are skipped, as before.
        Ok(signatures
            .iter()
            .filter_map(|sig| fetched.get(sig).cloned())
            .collect())
    }

    /// Fetch metadata (symbol, decimals) for unknown mints via DAS
    /// getAssetBatch. Mints already known are not requested again.
    /// Mint metadata is immutable → cached by mint id (same burn logic
    /// as decode cache).
    pub async fn get_asset_batch(
        &self,
        mints: &[String],
    ) -> Result<Vec<DasAsset>, ProviderError> {
        if mints.is_empty() {
            return Ok(Vec::new());
        }
        let cache = &self.config.cache_dir;

        let mut found: std::collections::HashMap<String, DasAsset> =
            std::collections::HashMap::new();
        let mut missing: Vec<String> = Vec::new();
        for mint in mints {
            match cache_read::<DasAsset>(cache, "assets", mint) {
                Some(asset) => {
                    found.insert(mint.clone(), asset);
                }
                None => missing.push(mint.clone()),
            }
        }

        for chunk in missing.chunks(100) {
            // Verified raw 2026-11-28: Helius now expects the params as a
            // BARE object ({"ids": [...]}). The documented array-wrapped
            // form ([{"ids": [...]}]) returns -32602 "invalid type: map,
            // expected a sequence". FRICTION_LOG F-02.
            let resp: Value = self
                .rpc_call(AllowedMethod::GetAssetBatch, json!({ "ids": chunk }))
                .await?;
            let assets: Vec<DasAsset> =
                serde_json::from_value(resp.get("result").cloned().unwrap_or(Value::Null))
                    .unwrap_or_default();
            for asset in &assets {
                cache_write(cache, "assets", &asset.id, asset, ASSET_CACHE_CAP);
            }
            for asset in assets {
                found.insert(asset.id.clone(), asset);
            }
        }
        Ok(mints
            .iter()
            .filter_map(|m| found.get(m).cloned())
            .collect())
    }

    /// Point-in-time SOL balance for `address`, in SOL (the RPC returns
    /// lamports). This is the one deliberate exception to "balances are
    /// derived from the ledger": a bank statement's header shows the
    /// *current* balance, which a partial ledger window cannot derive.
    /// Owner-approved addition to the read-only whitelist (2026-11-28
    /// review); still no historical balance calls.
    pub async fn get_balance(&self, address: &str) -> Result<f64, ProviderError> {
        Self::validate_address(address)?;
        let resp: Value = self
            .rpc_call(AllowedMethod::GetBalance, json!([address]))
            .await?;
        // Helius returns the balance under result.value alongside
        // result.context — never bare at result (verified raw 2026-11-28).
        let lamports = resp["result"]["value"].as_u64().ok_or_else(|| ProviderError::Rpc {
            code: -1,
            message: "getBalance returned no u64 at result.value".into(),
        })?;
        Ok(lamports as f64 / 1_000_000_000.0)
    }

    /// Privacy Rings recipient registration for up to 100 owners per call
    /// (API limit, verified M4.4). Result is ALIGNED TO REQUEST ORDER with
    /// `None` per unregistered owner — position, not content, is the answer.
    /// Point-in-time state (registration can change) → deliberately NOT
    /// cached, same posture as `get_balance`. A few credits per call.
    pub async fn get_user_records(
        &self,
        owners: &[String],
    ) -> Result<Vec<Option<SprUserRecord>>, ProviderError> {
        let mut out: Vec<Option<SprUserRecord>> = Vec::with_capacity(owners.len());
        for chunk in owners.chunks(100) {
            for o in chunk {
                Self::validate_address(o)?;
            }
            let resp: Value = self
                .rpc_call(AllowedMethod::GetUserRecords, json!({ "owners": chunk }))
                .await?;
            let records: Vec<Option<SprUserRecord>> =
                serde_json::from_value(resp.pointer("/result/records").cloned().unwrap_or(Value::Null))
                    .unwrap_or_default();
            // Defensive: the API documents request-order alignment, but a
            // short page would silently mislabel everyone after it. Pad with
            // None rather than trust a ragged response.
            out.extend(records.into_iter().chain(std::iter::repeat(None)).take(chunk.len()));
        }
        Ok(out)
    }

    /// The shielded half of ONE transaction, by signature. Returns an empty
    /// vec for public-only transactions — AND, observed 2026-11-30 (F-06),
    /// for shielded transactions whose index entry has aged out, so an empty
    /// result here must never be presented as proof a tx was NOT shielded.
    /// Per-click cost (M4.6 receipt attach) — deliberately NOT cached.
    pub async fn get_shielded_transactions_by_signature(
        &self,
        tx_signature: &str,
    ) -> Result<Vec<SprShieldedEntry>, ProviderError> {
        let resp: Value = self
            .rpc_call(
                AllowedMethod::GetShieldedTransactionsBySignature,
                // Param name is txSignature, NOT signature — the API's own
                // -32602 taught us (M4.4); the docs page omits params entirely.
                json!({ "txSignature": tx_signature }),
            )
            .await?;
        Ok(
            serde_json::from_value(resp.pointer("/result/transactions").cloned().unwrap_or(Value::Null))
                .unwrap_or_default(),
        )
    }

    /// Whitelisted JSON-RPC POST. The method must be in `AllowedMethod`;
    /// there is deliberately no generic passthrough. SPR (Privacy Rings)
    /// methods route to the `/v1/spr/<method>` path — the URL path AND the
    /// body method must match, or the API returns -32601 (verified raw
    /// 2026-11-30).
    async fn rpc_call(&self, method: AllowedMethod, params: Value) -> Result<Value, ProviderError> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": "chainstatement",
            "method": method.as_str(),
            "params": params,
        });
        let url = if method.is_spr() {
            self.config.spr_url(method.as_str())
        } else {
            self.config.rpc_url()
        };
        let mut last_err: Option<ProviderError> = None;

        for attempt in 0..MAX_RETRIES {
            match self.post_once(&url, &body).await {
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

// --- On-disk response cache (metered-endpoint burn guard) ---------------
//
// Signature/mint-keyed chain data is immutable, so entries are never
// invalidated. A repeat lookup of an already-paid signature must not
// re-bill the metered Enhanced Transactions API. Cache failures degrade
// to "just fetch it", never to an error.

const DECODE_CACHE_CAP: usize = 25_000;
const ASSET_CACHE_CAP: usize = 5_000;

fn cache_read<T: serde::de::DeserializeOwned>(
    root: &std::path::Path,
    ns: &str,
    key: &str,
) -> Option<T> {
    let path = root.join(ns).join(format!("{key}.json"));
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn cache_write(
    root: &std::path::Path,
    ns: &str,
    key: &str,
    value: &impl serde::Serialize,
    cap: usize,
) {
    let dir = root.join(ns);
    let _ = std::fs::create_dir_all(&dir);
    let Ok(bytes) = serde_json::to_vec(value) else {
        return;
    };
    if std::fs::write(dir.join(format!("{key}.json")), bytes).is_ok() {
        enforce_cache_cap(&dir, cap);
    }
}

/// FIFO-by-mtime eviction: once a namespace exceeds `cap` files, drop the
/// oldest 10%. Cached chain data re-fetches on demand, so eviction only
/// costs metered credits, never correctness.
fn enforce_cache_cap(dir: &std::path::Path, cap: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            if md.is_file() {
                Some((md.modified().unwrap_or(std::time::UNIX_EPOCH), e.path()))
            } else {
                None
            }
        })
        .collect();
    if files.len() <= cap {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    let evict = files.len() / 10 + 1;
    for (_, path) in files.into_iter().take(evict) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_roundtrips_and_enforces_cap() {
        let root = std::env::temp_dir().join(format!("cs-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        // Round-trip.
        cache_write(&root, "decode", "sigA", &json!({ "a": 1 }), 1000);
        let v: Option<Value> = cache_read(&root, "decode", "sigA");
        assert_eq!(v, Some(json!({ "a": 1 })));
        assert!(cache_read::<Value>(&root, "decode", "missing").is_none());

        // Cap: write 25 entries with cap 20 → oldest evicted.
        for i in 0..25 {
            cache_write(&root, "decode", &format!("k{i}"), &json!(i), 20);
        }
        let count = std::fs::read_dir(root.join("decode"))
            .unwrap()
            .flatten()
            .filter(|e| e.metadata().map(|m| m.is_file()).unwrap_or(false))
            .count();
        assert!(count <= 20, "cap enforced, got {count}");

        let _ = std::fs::remove_dir_all(&root);
    }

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

    // --- SPR fixture pins (M4.4 captures, re-verified 2026-11-30) ---------
    // These parse the RAW live captures in test-fixtures/spr/ — the serde
    // renames below are load-bearing (camelCase), same lesson as F-01.

    fn spr_fixture(name: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test-fixtures/spr")
            .join(name);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        serde_json::from_str(&raw).unwrap()
    }

    #[test]
    fn spr_user_records_parse_with_null_alignment() {
        let resp = spr_fixture("userrecords_mixed.json");
        let records: Vec<Option<SprUserRecord>> =
            serde_json::from_value(resp.pointer("/result/records").cloned().unwrap()).unwrap();
        assert_eq!(records.len(), 2);
        assert!(records[0].is_none(), "unregistered owner is null");
        let r = records[1].as_ref().expect("registered owner has a record");
        assert_eq!(r.owner, "5Vt1Mnq2b9ynV1EMXS564i5ZDuNudxm8ZG7yCXfH55M");
        assert_eq!(r.merge_encryption, 0);
        assert!(r.viewing_pubkey.len() > 40, "33-byte tagged X25519, base64");
    }

    #[test]
    fn spr_shielded_by_signature_parses_tx_viewing_key() {
        let resp = spr_fixture("shieldedbysig_mainnet.json");
        let txs: Vec<SprShieldedEntry> =
            serde_json::from_value(resp.pointer("/result/transactions").cloned().unwrap()).unwrap();
        assert_eq!(txs.len(), 1);
        let t = &txs[0].transaction;
        assert_eq!(t.slot, 467_025_494);
        assert_eq!(
            t.tx_viewing_pk,
            "BOP9u/X3TGpU3rM+hv3T4WngCphDcowWQDKIC/ZqK3gH"
        );
        assert_eq!(t.output_slots.len(), 2);
        assert_eq!(t.nullifiers.len(), 1);
        assert!(!t.proofless);
        assert!(!t.salt.is_empty());
    }

    #[test]
    fn spr_shielded_public_tx_returns_empty() {
        let resp = spr_fixture("shieldedbysig_public.json");
        let txs: Vec<SprShieldedEntry> =
            serde_json::from_value(resp.pointer("/result/transactions").cloned().unwrap()).unwrap();
        assert!(txs.is_empty());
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

    /// Live: getUserRecords through the /v1/spr path — registered owner from
    /// the M4.4 capture must come back registered, the owner's plain public
    /// wallet must come back null. Ignored by default (costs a few credits).
    #[tokio::test]
    #[ignore]
    async fn live_get_user_records() {
        let cfg = crate::config::AppConfig::from_env().expect("HELIUS_API_KEY in .env");
        let provider = HeliusProvider::new(cfg);
        let records = provider
            .get_user_records(&[
                "5Vt1Mnq2b9ynV1EMXS564i5ZDuNudxm8ZG7yCXfH55M".into(),
                "AY1xEM28JcLUkEgVW15wQFRrXtZgkeDxo9wrEuFSFSNH".into(),
            ])
            .await
            .expect("getUserRecords should succeed");
        assert_eq!(records.len(), 2);
        assert!(records[0].is_some(), "captured registered owner");
        assert!(records[1].is_none(), "owner wallet is not ring-registered");
    }

    /// Live: getShieldedTransactionsBySignature through the /v1/spr path.
    /// Asserts plumbing only — the result may legitimately be empty even for
    /// a known shielded tx (index retention, F-06), so no non-empty assert.
    #[tokio::test]
    #[ignore]
    async fn live_get_shielded_transactions_by_signature() {
        let cfg = crate::config::AppConfig::from_env().expect("HELIUS_API_KEY in .env");
        let provider = HeliusProvider::new(cfg);
        let txs = provider
            .get_shielded_transactions_by_signature(
                "5QVkeFTWxaAiwo1MBrDVvsLuLHoAfsvzXWz9pDTUyFUkWipfVQ73XaUT74qfLau3HLyxsaoMRKWZGSmF6pdsfJf",
            )
            .await
            .expect("SPR path call should succeed");
        for t in &txs {
            assert!(!t.transaction.tx_viewing_pk.is_empty());
        }
        println!("shielded entries: {}", txs.len());
    }
}
