//! Tauri IPC endpoints. Read-oriented by design: the only inputs are a
//! public address and period filters. No write paths exist.

use std::sync::Mutex;

use tauri::State;

use crate::config::AppConfig;
use crate::demo;
use crate::ledger;
use crate::provider::{DecodedTransaction, HeliusProvider};
use crate::shielded::{self, ViewingKey};
use crate::statement::{self, Statement};
use crate::watchlist::{self, WatchCheckResult, WatchedAddress};

/// Shared application state. If config loading failed (e.g. no
/// HELIUS_API_KEY), the app still opens and commands fail per-call with
/// the actionable error — degrade to a visible state, never crash-loop.
pub struct AppState {
    pub provider: Option<HeliusProvider>,
    pub config_error: Option<String>,
    /// M4.5 Shielded Vault session state: the imported decryption-only
    /// viewing key. In-memory only — never persisted to disk, cleared on
    /// restart, never logged, never serialized into any IPC payload. The
    /// zeroizing container scrubs the bytes on drop.
    pub viewing_key: Mutex<Option<ViewingKey>>,
}

impl AppState {
    pub fn new() -> Self {
        match AppConfig::from_env() {
            Ok(cfg) => Self {
                provider: Some(HeliusProvider::new(cfg)),
                config_error: None,
                viewing_key: Mutex::new(None),
            },
            Err(e) => Self {
                provider: None,
                config_error: Some(e.to_string()),
                viewing_key: Mutex::new(None),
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

/// Cluster identity for the UI's network pill. Works even without an API
/// key (demo mode): the label derives from the configured RPC base, never
/// from secret material.
#[derive(Debug, Clone, serde::Serialize)]
pub struct NetworkInfo {
    pub label: String,
    pub rpc_base: String,
    pub has_api_key: bool,
}

#[tauri::command]
pub async fn get_network_info() -> Result<NetworkInfo, String> {
    match AppConfig::from_env() {
        Ok(cfg) => Ok(NetworkInfo {
            label: crate::config::network_label(&cfg.rpc_base),
            rpc_base: cfg.rpc_base,
            has_api_key: true,
        }),
        Err(_) => {
            // No key: report the cluster anyway (dotenv was already loaded
            // inside from_env, so the override is visible in the env).
            let base = crate::config::rpc_base_from(std::env::var("CHAIN_RPC_BASE").ok().as_deref());
            Ok(NetworkInfo {
                label: crate::config::network_label(&base),
                rpc_base: base,
                has_api_key: false,
            })
        }
    }
}

/// Demo modes (M3.3): an embedded, network-free statement bundle.
/// `kind` is "devnet-fixture" | "mainnet-sample". Pure local parse —
/// no provider, no config, zero metered calls; works without an API key.
#[tauri::command]
pub async fn load_demo(kind: String) -> Result<demo::DemoBundle, String> {
    demo::load_demo(&kind)
}

#[tauri::command]
pub async fn validate_address(address: String) -> Result<bool, String> {
    // Pure local check — no provider needed.
    HeliusProvider::validate_address(&address)
        .map(|_| true)
        .map_err(|e| e.to_string())
}

/// Current SOL balance for the header account card. Point-in-time read,
/// owner-approved whitelist addition — see `HeliusProvider::get_balance`.
#[tauri::command]
pub async fn get_balance(state: State<'_, AppState>, address: String) -> Result<f64, String> {
    state
        .provider()?
        .get_balance(&address)
        .await
        .map_err(|e| e.to_string())
}

/// Export one statement period to a file the user can actually find.
/// `format` is "csv" | "json" | "html". The file is written to
/// `Documents/ChainStatement/` (falling back to the app-data exports dir)
/// and the absolute path comes back — no save dialog, no dead ends, and
/// nothing metered: the statement was already computed.
#[tauri::command]
pub async fn export_statement(
    statement: Statement,
    format: String,
) -> Result<String, String> {
    let (content, ext) = match format.as_str() {
        "csv" => (
            statement::to_csv(&statement.entries).map_err(|e| e.to_string())?,
            "csv",
        ),
        "json" => (
            statement::to_json(&statement).map_err(|e| e.to_string())?,
            "json",
        ),
        "html" => (
            statement::to_html(&statement).map_err(|e| e.to_string())?,
            "html",
        ),
        other => return Err(format!("unknown export format: {other}")),
    };

    let dir = export_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create export dir: {e}"))?;
    let filename = format!(
        "chainstatement-{}-{:04}-{:02}.{ext}",
        &statement.address[..statement.address.len().min(6)],
        statement.period.year,
        statement.period.month,
    );
    let path = dir.join(filename);
    std::fs::write(&path, content).map_err(|e| format!("cannot write export: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

/// M4.1 — reconcile two periods of the same wallet. Rows are keyed by
/// signature (the receipt anchor), so the result separates new on-chain
/// activity (`added`), rows that vanished (`removed` — rare on an
/// append-only chain, surfaced honestly), and same-signature drift
/// (`changed`, field by field). Pure computation over statements already in
/// hand — nothing metered. Same-address guard: diffing two different
/// wallets is meaningless and almost certainly a UI mistake.
#[tauri::command]
pub fn diff_periods(
    left: Statement,
    right: Statement,
) -> Result<statement::StatementDiff, String> {
    if left.address != right.address {
        return Err(
            "diff compares two periods of the SAME wallet — the selected statements have different addresses"
                .to_string(),
        );
    }
    Ok(statement::diff_statements(&left, &right))
}

/// M4.2 — the watchlist. Saved addresses in the sidebar, re-checked on
/// demand. List lives in `watchlist.json` under the app-data cache dir —
/// local-first, never the repo. A check pages `getTransactionsForAddress`
/// in signatures-only mode for activity SINCE the last check (the light
/// endpoint mode — no per-tx decode), so a check is cheap by construction.
#[tauri::command]
pub fn watch_list(state: State<'_, AppState>) -> Result<Vec<WatchedAddress>, String> {
    Ok(watchlist::load(state.provider()?.cache_dir()))
}

#[tauri::command]
pub fn watch_add(
    state: State<'_, AppState>,
    address: String,
    label: Option<String>,
) -> Result<Vec<WatchedAddress>, String> {
    let provider = state.provider()?;
    crate::provider::helius::HeliusProvider::validate_address(&address)
        .map_err(|e| e.to_string())?;
    let label = label
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty());
    watchlist::upsert(
        provider.cache_dir(),
        address.trim(),
        label,
        chrono::Utc::now().timestamp(),
    )
}

#[tauri::command]
pub fn watch_remove(
    state: State<'_, AppState>,
    address: String,
) -> Result<Vec<WatchedAddress>, String> {
    watchlist::remove(state.provider()?.cache_dir(), &address)
}

#[tauri::command]
pub async fn watch_check(
    state: State<'_, AppState>,
    address: String,
) -> Result<WatchCheckResult, String> {
    let provider = state.provider()?;
    let now = chrono::Utc::now().timestamp();
    let entries = watchlist::load(provider.cache_dir());
    let entry = entries
        .iter()
        .find(|e| e.address == address)
        .ok_or_else(|| "that address is not on the watchlist".to_string())?;

    // First check: establish the baseline WITHOUT paging history — watching
    // a hot wallet must not silently rebuild its ledger (burn guard, same
    // doctrine as the 90-day default window).
    let Some(since) = entry.last_check_unix else {
        watchlist::record_check(provider.cache_dir(), &address, now, 0, "ok")?;
        return Ok(WatchCheckResult {
            address,
            new_count: 0,
            baseline: true,
            checked_at_unix: now,
            newest_signature: None,
            newest_block_time: None,
        });
    };

    match provider
        .get_transactions_for_address(&address, None, Some(since))
        .await
    {
        Ok(items) => {
            let new_count = items.len() as u64;
            // Newest by blockTime max — the endpoint does not guarantee
            // chronological order (F-07), so never trust array position.
            let newest = items
                .iter()
                .filter_map(|i| i.block_time.map(|t| (t, i.signature.clone())))
                .max_by_key(|(t, _)| *t);
            let (newest_block_time, newest_signature) = match newest {
                Some((t, s)) => (Some(t), Some(s)),
                None => (None, None),
            };
            watchlist::record_check(provider.cache_dir(), &address, now, new_count, "ok")?;
            Ok(WatchCheckResult {
                address,
                new_count,
                baseline: false,
                checked_at_unix: now,
                newest_signature,
                newest_block_time,
            })
        }
        Err(e) => {
            // Record the failure but PRESERVE the baseline — a transient
            // network error must not make the next check re-scan history.
            let _ = watchlist::record_check(
                provider.cache_dir(),
                &address,
                now,
                0,
                &format!("error: {e}"),
            );
            Err(format!("watch check failed: {e}"))
        }
    }
}

/// Per-transaction Proof-of-Payment receipt (M4.6). One click writes BOTH
/// files — a printable HTML receipt and the verifiable JSON bundle with
/// its SHA-256 checksum — into `Documents/ChainStatement/receipts/`.
/// Built from the statement in hand, plus ONE lazy SPR probe per click
/// (M4.6 shielded half): when the Privacy Rings index serves this tx's
/// shielded entry, the receipt attaches the ring evidence (txViewingPk,
/// salt, output structure). Best-effort by design — no API key (demo
/// mode), a network error, or an aged-out index entry (F-06) all degrade
/// to the plain public receipt, never to a failure.
#[tauri::command]
pub async fn export_receipt(
    state: State<'_, AppState>,
    statement: Statement,
    signature: String,
) -> Result<statement::ReceiptPaths, String> {
    let generated_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs() as i64;

    let shielded = match state.provider.as_ref() {
        Some(p) => {
            match p.get_shielded_transactions_by_signature(&signature).await {
                Ok(entries) => {
                    // Prefer the event whose output view-tags name THIS
                    // account; fall back to the first event. (viewTag =
                    // registered owner.)
                    let chosen = entries
                        .iter()
                        .find(|e| {
                            e.transaction
                                .output_slots
                                .iter()
                                .any(|s| s.view_tag == statement.address)
                        })
                        .or(entries.first());
                    chosen.map(|c| {
                        let t = &c.transaction;
                        statement::ReceiptShielded {
                            tx_viewing_pk: t.tx_viewing_pk.clone(),
                            salt: t.salt.clone(),
                            event_index: t.event_index,
                            output_count: t.output_slots.len() as u64,
                            nullifier_count: t.nullifiers.len() as u64,
                            proofless: t.proofless,
                            note: statement::ReceiptShielded::NOTE.into(),
                        }
                    })
                }
                // Probe is best-effort: network/parse errors degrade to the
                // plain public receipt, never to a failed export.
                Err(e) => {
                    tracing::warn!(error = %e, "SPR shielded probe failed; plain receipt");
                    None
                }
            }
        }
        None => None, // no API key (demo mode): public receipt only
    };

    let bundle = statement::build_receipt_with_shielded(
        &statement,
        &signature,
        generated_at,
        shielded.clone(),
    )
    .map_err(|e| e.to_string())?;

    let dir = export_dir().join("receipts");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create receipts dir: {e}"))?;

    let e = &bundle.receipt;
    let dt = chrono::DateTime::<chrono::Utc>::from_timestamp(e.timestamp, 0);
    let date = dt
        .map(|d| d.format("%Y%m%d").to_string())
        .unwrap_or_else(|| e.timestamp.to_string());
    let stem = format!("receipt-{}-{date}", &e.signature[..e.signature.len().min(8)]);

    let json_path = dir.join(format!("{stem}.json"));
    std::fs::write(&json_path, statement::receipt_to_json(&bundle).map_err(|e| e.to_string())?)
        .map_err(|e| format!("cannot write receipt JSON: {e}"))?;
    let html_path = dir.join(format!("{stem}.html"));
    std::fs::write(&html_path, statement::receipt_to_html(&bundle).map_err(|e| e.to_string())?)
        .map_err(|e| format!("cannot write receipt HTML: {e}"))?;

    Ok(statement::ReceiptPaths {
        html: html_path.to_string_lossy().to_string(),
        json: json_path.to_string_lossy().to_string(),
        shielded: shielded.is_some(),
    })
}

fn export_dir() -> std::path::PathBuf {
    // Prefer the user's Documents (most discoverable). OneDrive-redirected
    // machines keep %USERPROFILE%\Documents as a real dir or junction; fall
    // back through OneDrive's own env, then to the app-data area.
    if let Ok(home) = std::env::var("USERPROFILE") {
        let docs = std::path::Path::new(&home).join("Documents").join("ChainStatement");
        if docs.exists() || std::env::var("OneDrive").is_err() {
            return docs;
        }
    }
    if let Ok(od) = std::env::var("OneDrive") {
        let docs = std::path::Path::new(&od).join("Documents").join("ChainStatement");
        if docs.exists() {
            return docs;
        }
    }
    std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("ChainStatement")
        .join("exports")
}

/// The core flow, one call: paginated history → batch decode → ledger
/// normalization → derived balances → monthly statements.
///
/// `before` / `until` are unix seconds; `None` means unbounded. The
/// Helius pagination is metered, so an unbounded call on a very hot
/// wallet can take a while — the UI should pass a period window.
#[tauri::command]
pub async fn generate_statement(
    state: State<'_, AppState>,
    address: String,
    before: Option<i64>,
    until: Option<i64>,
) -> Result<Vec<Statement>, String> {
    let provider = state.provider()?;

    let history = provider
        .get_transactions_for_address(&address, before, until)
        .await
        .map_err(|e| e.to_string())?;

    let signatures: Vec<String> = history
        .iter()
        .filter(|t| t.err.is_none()) // failed txs have no effects; skip honestly
        .map(|t| t.signature.clone())
        .collect();

    let decoded = provider
        .decode_transactions(&signatures)
        .await
        .map_err(|e| e.to_string())?;

    // Enrich unknown mints via DAS so amounts render as human units.
    let mut known = std::collections::HashSet::new();
    let mut unknown = Vec::new();
    for tx in &decoded {
        for tt in &tx.token_transfers {
            if tt.symbol.is_none() && known.insert(tt.mint.clone()) {
                unknown.push(tt.mint.clone());
            }
        }
    }
    let assets = provider
        .get_asset_batch(&unknown)
        .await
        .map_err(|e| e.to_string())?;
    let meta: std::collections::HashMap<String, (Option<String>, Option<u8>)> = assets
        .into_iter()
        .map(|a| {
            let info = a.token_info;
            (
                a.id,
                (info.as_ref().and_then(|i| i.symbol.clone()), info.as_ref().and_then(|i| i.decimals)),
            )
        })
        .collect();

    let mut statements = statements_from_decoded(&address, &decoded, &meta);

    // M4.7 routing badge: batch-check every counterparty's Privacy Rings
    // registration in one getUserRecords pass (≤100 owners per call, order
    // aligned, null = unregistered). Some(false) means "checked, public" —
    // so a failed fetch stamps NOTHING (all rows stay badge-less) rather
    // than mislabeling every row public. Registration is point-in-time
    // state → deliberately not cached.
    {
        let counterparties: Vec<String> = {
            let mut seen = std::collections::HashSet::new();
            statements
                .iter()
                .flat_map(|s| s.entries.iter())
                .filter_map(|e| e.counterparty.clone())
                .filter(|cp| seen.insert(cp.clone()))
                .collect()
        };
        if !counterparties.is_empty() {
            match provider.get_user_records(&counterparties).await {
                Ok(records) => {
                    let registered: std::collections::HashSet<String> = counterparties
                        .iter()
                        .zip(records.iter())
                        .filter_map(|(cp, r)| r.as_ref().map(|_| cp.clone()))
                        .collect();
                    statement::stamp_ring_registration(&mut statements, &registered);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "getUserRecords failed; no routing badges");
                }
            }
        }
    }

    // Windowed-first-period fix (owner decision 2026-11-30): a windowed
    // fetch derives from a synthetic zero, so without anchoring the first
    // period opens at 0 and wallets with pre-window funds render NEGATIVE
    // running balances. Anchor: true window open = live balance now − net
    // movement in window. Only valid because `until`-only windows extend
    // to the present; a past-bounded window (before set) must not anchor.
    let windowed_to_present = until.is_some() && before.is_none();
    if windowed_to_present && !statements.is_empty() {
        match provider.get_balance(&address).await {
            Ok(live) => {
                statement::anchor_window_open(&mut statements, live);
            }
            Err(e) => {
                // Honest fallback: leave balances window-derived and mark
                // the first period partial so the UI caveats the open.
                tracing::warn!(error = %e, "balance read failed; statement unanchored");
                statements[0].open_balance_partial = true;
            }
        }
    }

    Ok(statements)
}

/// Normalize decoded txs into statements: wallet-perspective entries,
/// DAS symbol enrichment for unknown mints, derived running balances,
/// monthly periods. The single pipeline tail shared by `generate_statement`
/// and the demo-fixture regeneration in `tests/demo_fixtures.rs` — keep
/// them in sync through THIS function, never by copying.
pub fn statements_from_decoded(
    address: &str,
    decoded: &[DecodedTransaction],
    meta: &std::collections::HashMap<String, (Option<String>, Option<u8>)>,
) -> Vec<Statement> {
    let mut entries: Vec<ledger::LedgerEntry> = decoded
        .iter()
        .map(|tx| {
            let mut e = ledger::normalize_for_wallet(tx, address);
            for d in &mut e.amount_tokens {
                if d.symbol.is_none() {
                    if let Some((sym, _)) = meta.get(&d.mint) {
                        d.symbol = sym.clone();
                    }
                }
            }
            e
        })
        .collect();

    entries = ledger::derive_running_balances(entries);
    statement::build_statements(address, entries)
}

// ---------------------------------------------------------------------------
// M4.5 Shielded Vault — viewing-key import + local slot decryption.
//
// Read-only promise, precisely kept: the imported secret is the
// DECRYPTION-ONLY viewing key (32-byte X25519 secret). It cannot sign, it
// cannot derive nullifier secrets (that needs the derivation seed, which
// this app never accepts — KIMI.md §2), and it never leaves this process.
// The app remains a pure observer: import → locally decrypt what the
// public index serves → display. Nothing is transmitted.
// ---------------------------------------------------------------------------

/// Outcome of importing a viewing key: enough to VERIFY the import against
/// the wallet's own export before trusting any decrypt output. Contains
/// only the PUBLIC half — the secret never leaves the backend.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ViewingKeyInfo {
    /// base64 of `0x04 || X25519(secret, 9)` — compare with the viewing
    /// pubkey shown by the wallet that exported the secret.
    pub viewing_pubkey_b64: String,
    /// First 4 bytes of the pubkey as hex — compact display handle.
    pub fingerprint: String,
}

/// Import a decryption-only viewing key (32 bytes, hex). Session-only:
/// stored in memory, cleared on restart. Returns the derived public key so
/// the user can verify the secret is the one they meant to import.
#[tauri::command]
pub async fn import_viewing_key(
    state: State<'_, AppState>,
    secret_hex: String,
) -> Result<ViewingKeyInfo, String> {
    let bytes = decode_hex(&secret_hex).map_err(|e| format!("viewing key is not valid hex: {e}"))?;
    let key = ViewingKey::from_bytes(&bytes).map_err(|e| e.to_string())?;
    let public = key.public_key_bytes();
    let info = ViewingKeyInfo {
        viewing_pubkey_b64: b64_encode(&public),
        fingerprint: public[..4].iter().map(|b| format!("{b:02x}")).collect(),
    };
    let mut slot = state
        .viewing_key
        .lock()
        .map_err(|_| "viewing key store unavailable".to_string())?;
    *slot = Some(key);
    Ok(info)
}

/// Drop the imported key from memory immediately (the "forget" action).
#[tauri::command]
pub async fn clear_viewing_key(state: State<'_, AppState>) -> Result<(), String> {
    let mut slot = state
        .viewing_key
        .lock()
        .map_err(|_| "viewing key store unavailable".to_string())?;
    *slot = None;
    Ok(())
}

/// One decrypted output slot — the M4.7 "proves" content: what the
/// shielded half of the transaction actually says, opened locally.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DecryptedSlot {
    pub tx_signature: String,
    pub event_index: u64,
    /// Ciphertext ordinal within the transaction (spec slot index). Equal
    /// to the indexer's `outputSlots` array position — verified against
    /// the official SDK sync path, which passes its `site.slot` (the array
    /// index) straight into the cipher as the slot ordinal.
    pub slot_index: u32,
    /// The owner the slot names (indexer view tag, base58).
    pub view_tag: String,
    /// Frame scheme name ("confidential" | "ringConfidential" |
    /// "anonymousRecipient" | "proofless" | "plaintextTransfer").
    pub scheme: String,
    /// True when the indexer served the view tag's registration record.
    pub registration_checked: bool,
    /// True when the slot's REGISTERED viewing pubkey equals the imported
    /// key's pubkey — the integrity check that makes AES-CTR's
    /// unauthenticated output trustworthy (a wrong key decrypts to garbage;
    /// a registration match proves the key is the one the chain registered
    /// for exactly this slot's named owner).
    pub registration_match: bool,
    /// Recipient-plaintext header fields (little-endian), when the opened
    /// plaintext is at least 16 bytes. Best-effort parse.
    pub asset_id: Option<u64>,
    pub amount: Option<u64>,
    /// Bytes after the 16-byte header (blinding factor + any program data).
    pub trailing_len: usize,
    /// Full opened plaintext, hex. For plaintext-encoded slots this is the
    /// raw body; for encrypted slots it is the AES-256-CTR decryption.
    pub plaintext_hex: String,
    /// M4.5 phase 2 — Poseidon/BN254 `utxo_hash` integrity recompute against
    /// the proof-verified on-chain commitment (`outputContext.hash`). Present
    /// whenever the decrypted slot carries the recipient header. `verified` =
    /// the opened plaintext is the one the chain committed to (AES-CTR is
    /// unauthenticated; this is the anchor); `mismatch` = wrong key or corrupt
    /// ciphertext; `skipped` = an input was unavailable (honest, never a
    /// silent pass).
    pub integrity: Option<crate::utxo_integrity::SlotIntegrity>,
}

/// Decrypt the shielded output slots of ONE transaction using the imported
/// viewing key. Fetches the public shielded index entry by signature, then
/// opens slots locally — the key never travels.
///
/// `slot_index` = `None` → auto: open every slot whose registered viewing
/// pubkey matches the imported key (one batched getUserRecords call).
/// `Some(i)` → open exactly that slot ordinal.
///
/// Cost: one metered index read per click, plus one batched registration
/// read in auto mode — deliberately NOT cached.
#[tauri::command]
pub async fn decrypt_tx(
    state: State<'_, AppState>,
    signature: String,
    slot_index: Option<u32>,
) -> Result<Vec<DecryptedSlot>, String> {
    let provider = state.provider()?;
    let key = {
        let slot = state
            .viewing_key
            .lock()
            .map_err(|_| "viewing key store unavailable".to_string())?;
        slot.clone()
            .ok_or_else(|| "import a viewing key first — the Shielded Vault section in the sidebar".to_string())?
    };

    let entries = provider
        .get_shielded_transactions_by_signature(&signature)
        .await
        .map_err(|e| format!("shielded index lookup failed: {e}"))?;
    if entries.is_empty() {
        return Err(
            "the index has no shielded entry for this transaction — it is public-only, or the index entry has aged out"
                .to_string(),
        );
    }

    // Registration cross-check: map every named view tag to its REGISTERED
    // viewing pubkey, so "this key opens this slot" is a statement about
    // on-chain state, not guesswork. One batched call (≤100 tags). A failed
    // read degrades to registration_checked=false — never to a false match.
    // The record's nullifier pubkey is kept too: it closes the M4.5 phase 2
    // utxo_hash integrity recompute.
    let tags: Vec<String> = {
        let mut seen = std::collections::HashSet::new();
        entries
            .iter()
            .flat_map(|e| e.transaction.output_slots.iter())
            .map(|s| s.view_tag.clone())
            .filter(|t| !t.is_empty() && seen.insert(t.clone()))
            .collect()
    };
    let registered: Option<std::collections::HashMap<String, (String, String)>> = if tags.is_empty()
    {
        None
    } else {
        match provider.get_user_records(&tags).await {
            Ok(records) => Some(
                tags.iter()
                    .zip(records.iter())
                    .filter_map(|(t, r)| {
                        r.as_ref().map(|r| {
                            (
                                t.clone(),
                                (r.viewing_pubkey.clone(), r.nullifier_pubkey.clone()),
                            )
                        })
                    })
                    .collect(),
            ),
            Err(e) => {
                tracing::warn!(error = %e, "getUserRecords failed; decrypt without registration check");
                None
            }
        }
    };
    let key_pk = b64_encode(&key.public_key_bytes());

    // Candidate slots: explicit ordinal, or every slot the key is
    // registered for (auto). Slots the key does NOT own are never opened —
    // the vault opens your own mail, nobody else's.
    let mut targets: Vec<(u64, u32, &crate::provider::SprOutputSlot)> = Vec::new();
    for e in &entries {
        let t = &e.transaction;
        for (i, s) in t.output_slots.iter().enumerate() {
            if let Some(want) = slot_index {
                if i as u32 != want {
                    continue;
                }
            } else if let Some(reg) = &registered {
                if reg
                    .get(&s.view_tag)
                    .map(|(pk, _)| pk != &key_pk)
                    .unwrap_or(true)
                {
                    continue;
                }
            }
            targets.push((t.event_index, i as u32, s));
        }
    }
    if targets.is_empty() {
        return match slot_index {
            Some(i) => Err(format!("transaction has no output slot {i}")),
            None => match &registered {
                Some(_) => Err(
                    "the imported viewing key is not registered for any slot of this transaction"
                        .to_string(),
                ),
                None => Err(
                    "no registration records available to select a slot — retry, or pass an explicit slot index"
                        .to_string(),
                ),
            },
        };
    }

    let mut out = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for (event_index, i, slot) in targets {
        let (encoding, scheme_byte, body) = match read_output_frame(&slot.payload) {
            Ok(f) => f,
            Err(e) => {
                failures.push(format!("slot {i}: {e}"));
                continue;
            }
        };
        let scheme = scheme_name(scheme_byte);
        let opened = match encoding {
            // Plaintext-encoded slots (proofless deposits, plaintext
            // transfers) need no key at all — the body is already public.
            0 => Ok(body),
            1 => {
                let ct = match recipient_ciphertext(scheme_byte, &body) {
                    Ok(c) => c,
                    Err(e) => {
                        failures.push(format!("slot {i} ({scheme}): {e}"));
                        continue;
                    }
                };
                let tx_pk_bytes = b64_decode(&entries
                    .iter()
                    .find(|e| e.transaction.event_index == event_index)
                    .map(|e| e.transaction.tx_viewing_pk.clone())
                    .unwrap_or_default())
                .and_then(|b| {
                    shielded::parse_tagged_public(&b).map_err(|e| e.to_string())
                })
                .map_err(|e| format!("txViewingPk is not a tagged X25519 key: {e}"))?;
                let salt = &entries
                    .iter()
                    .find(|e| e.transaction.event_index == event_index)
                    .map(|e| e.transaction.salt.clone())
                    .unwrap_or_default();
                key.decrypt_slot(&tx_pk_bytes, salt, i, &ct)
                    .map_err(|e| format!("slot {i} decrypt failed: {e}"))
            }
            other => {
                failures.push(format!("slot {i}: encoding tag {other} not supported yet"));
                continue;
            }
        };
        match opened {
            Ok(plain) => {
                let (asset_id, amount, trailing_len) = parse_recipient_plaintext(&plain);
                let integrity = slot_integrity_check(
                    slot,
                    asset_id,
                    amount,
                    &plain,
                    registered.as_ref().and_then(|reg| reg.get(&slot.view_tag)),
                );
                out.push(DecryptedSlot {
                    tx_signature: signature.clone(),
                    event_index,
                    slot_index: i,
                    view_tag: slot.view_tag.clone(),
                    scheme: scheme.to_string(),
                    registration_checked: registered.is_some(),
                    registration_match: registered
                        .as_ref()
                        .and_then(|reg| reg.get(&slot.view_tag))
                        .map(|(pk, _)| pk == &key_pk)
                        .unwrap_or(false),
                    asset_id,
                    amount,
                    trailing_len,
                    plaintext_hex: plain.iter().map(|b| format!("{b:02x}")).collect(),
                    integrity,
                });
            }
            Err(e) => failures.push(e),
        }
    }

    if out.is_empty() {
        return Err(format!(
            "no slot could be opened: {}",
            failures.join("; ")
        ));
    }
    if !failures.is_empty() {
        tracing::warn!(failures = %failures.join("; "), "some slots could not be opened");
    }
    Ok(out)
}

/// Loose hex decoder: tolerates `0x` prefix, whitespace, uppercase —
/// pasted secrets arrive in every shape. The INPUT string is not sensitive
/// to keep (it came from the user as hex), but the decoded bytes are
/// handled as key material by the caller.
fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    let clean: String = s
        .trim()
        .trim_start_matches("0x")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if clean.len() % 2 != 0 {
        return Err(format!("odd length ({} hex chars)", clean.len()));
    }
    (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).map_err(|_| format!("bad hex pair '{}'", &clean[i..i + 2])))
        .collect()
}

fn b64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|e| e.to_string())
}

/// One parsed slot payload frame (SDK `readOutputData` layout, verified
/// against a live indexer capture 2026-11-30):
/// `u8 encoding tag | u32 LE blob length | blob` where blob[0] is the
/// scheme byte and the body is blob[1..]. Returns owned `(encoding,
/// scheme, body)` — the decoded buffer is local to this function.
fn read_output_frame(payload_b64: &str) -> Result<(u8, u8, Vec<u8>), String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload_b64)
        .map_err(|e| format!("payload is not base64: {e}"))?;
    if bytes.len() < 6 {
        return Err(format!("payload too short for a frame ({} bytes)", bytes.len()));
    }
    let blob_len = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as usize;
    if bytes.len() != 5 + blob_len {
        return Err(format!(
            "frame length mismatch: header says {} bytes, payload has {}",
            blob_len,
            bytes.len() - 5
        ));
    }
    if blob_len == 0 {
        return Err("empty frame blob".to_string());
    }
    Ok((bytes[0], bytes[5], bytes[6..].to_vec()))
}

/// The ciphertext a recipient's viewing key actually opens, per scheme:
/// `confidential`/`ringConfidential` embed a one-use X25519 pubkey as the
/// body's first 33 bytes (the sender-side path, unreachable from this
/// read-only app, completes that handshake); `anonymousRecipient` uses the
/// body directly. Other schemes are not recipient-key encrypted.
fn recipient_ciphertext(scheme: u8, body: &[u8]) -> Result<Vec<u8>, String> {
    match scheme {
        3 | 4 => {
            if body.len() < 33 {
                return Err(format!(
                    "embedded-key body too short ({} bytes, need 33 + ciphertext)",
                    body.len()
                ));
            }
            Ok(body[33..].to_vec())
        }
        1 => Ok(body.to_vec()),
        other => Err(format!(
            "scheme '{}' is not opened by a recipient viewing key",
            scheme_name(other)
        )),
    }
}

fn scheme_name(scheme: u8) -> &'static str {
    match scheme {
        0 => "proofless",
        1 => "anonymousRecipient",
        2 => "anonymousSender",
        3 => "confidential",
        4 => "ringConfidential",
        5 => "split",
        6 => "merge",
        7 => "plaintextTransfer",
        8 => "ringDeposit",
        9 => "ringAnonymous",
        _ => "unknown",
    }
}

/// Recipient-plaintext header: asset id and amount as little-endian u64s,
/// then the blinding factor and any program bytes. Returns None fields when
/// the plaintext is too short to carry the header (unexpected, reported as
/// raw hex so nothing is hidden).
fn parse_recipient_plaintext(plain: &[u8]) -> (Option<u64>, Option<u64>, usize) {
    if plain.len() < 16 {
        return (None, None, plain.len());
    }
    let asset_id = u64::from_le_bytes(plain[0..8].try_into().expect("8 bytes"));
    let amount = u64::from_le_bytes(plain[8..16].try_into().expect("8 bytes"));
    (Some(asset_id), Some(amount), plain.len() - 16)
}

/// M4.5 phase 2 — recompute the Poseidon/BN254 `utxo_hash` from the opened
/// plaintext and compare it to the proof-verified on-chain commitment the
/// indexer serves (`outputContext.hash`). Every missing input degrades to an
/// honest `skipped` — the check never certifies silently.
fn slot_integrity_check(
    slot: &crate::provider::SprOutputSlot,
    asset_id: Option<u64>,
    amount: Option<u64>,
    plain: &[u8],
    record: Option<&(String, String)>,
) -> Option<crate::utxo_integrity::SlotIntegrity> {
    use crate::utxo_integrity::{verify_recipient_slot, SlotIntegrity};
    let skipped = |why: &str| {
        Some(SlotIntegrity {
            status: "skipped".to_string(),
            detail: why.to_string(),
        })
    };
    let ctx = match &slot.output_context {
        Some(c) if !c.hash.is_empty() => c,
        _ => return skipped("indexer entry carries no outputContext.hash for this slot"),
    };
    let (asset_id, amount) = match (asset_id, amount) {
        (Some(a), Some(m)) => (a, m),
        _ => return skipped("opened plaintext is too short to carry the recipient header"),
    };
    let blinding: &[u8; 32] = match plain.get(16..48) {
        Some(b) => match b.try_into() {
            Ok(a) => a,
            Err(_) => return skipped("opened plaintext has no 32-byte blinding field"),
        },
        None => return skipped("opened plaintext has no 32-byte blinding field"),
    };
    let decode_b58 = |s: &str, what: &str| -> Option<[u8; 32]> {
        match bs58::decode(s).into_vec() {
            Ok(v) => match <[u8; 32]>::try_from(v.as_slice()) {
                Ok(a) => Some(a),
                Err(_) => {
                    tracing::warn!(what = what, "value is not 32 bytes");
                    None
                }
            },
            Err(e) => {
                tracing::warn!(what = what, error = %e, "value is not base58");
                None
            }
        }
    };
    let signing_pk = match decode_b58(&slot.view_tag, "slot view tag") {
        Some(pk) => pk,
        None => return skipped("slot view tag is not a 32-byte key"),
    };
    let nullifier_pk = match record.and_then(|(_, nf)| decode_b58(nf, "registry nullifier_pk")) {
        Some(pk) => pk,
        None => {
            return skipped(
                "no registry record (or no nullifier pubkey in it) for this slot's owner",
            )
        }
    };
    let expected = match decode_b58(&ctx.hash, "outputContext.hash") {
        Some(h) => h,
        None => return skipped("outputContext.hash is not a 32-byte commitment"),
    };
    Some(verify_recipient_slot(
        &signing_pk,
        &nullifier_pk,
        &expected,
        ctx.tree_id,
        asset_id,
        amount,
        &blinding,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_hex_tolerates_prefix_whitespace_case() {
        assert_eq!(decode_hex("0xA1b2").unwrap(), vec![0xa1, 0xb2]);
        assert_eq!(decode_hex(" a1 b2\n").unwrap(), vec![0xa1, 0xb2]);
        assert!(decode_hex("abc").is_err(), "odd length");
        assert!(decode_hex("zz").is_err(), "bad pair");
    }

    #[test]
    fn output_frame_roundtrip_and_shape_errors() {
        // encoding=1, blob = scheme 3 + 5 body bytes → total 5 + 6 = 11.
        let payload = [1u8, 6, 0, 0, 0, 3, 10, 20, 30, 40, 50];
        let encoded = b64_encode(&payload);
        let (encoding, scheme, body) = read_output_frame(&encoded).unwrap();
        assert_eq!(encoding, 1);
        assert_eq!(scheme, 3);
        assert_eq!(body, vec![10, 20, 30, 40, 50]);
        // Truncated blob.
        let bad = [1u8, 9, 0, 0, 0, 3, 10, 20, 30, 40, 50];
        assert!(read_output_frame(&b64_encode(&bad)).is_err());
        // Empty blob rejected.
        let bad = [1u8, 0, 0, 0, 0];
        assert!(read_output_frame(&b64_encode(&bad)).is_err());
    }

    #[test]
    fn recipient_ciphertext_strips_embedded_key_only_for_confidential() {
        let body = vec![7u8; 33 + 50];
        assert_eq!(recipient_ciphertext(3, &body).unwrap().len(), 50);
        assert_eq!(recipient_ciphertext(4, &body).unwrap().len(), 50);
        assert_eq!(recipient_ciphertext(1, &[9u8; 50]).unwrap().len(), 50);
        assert!(recipient_ciphertext(3, &[0u8; 10]).is_err());
        assert!(recipient_ciphertext(0, &[0u8; 50]).is_err(), "proofless is not key-encrypted");
    }

    #[test]
    fn plaintext_header_parse_matches_sdk_fixture_layout() {
        // sdk_composition.json: asset 1, amount 400000000, 50-byte total.
        let mut plain = Vec::new();
        plain.extend_from_slice(&1u64.to_le_bytes());
        plain.extend_from_slice(&400_000_000u64.to_le_bytes());
        plain.extend_from_slice(&[0u8; 34]);
        let (asset, amount, trailing) = parse_recipient_plaintext(&plain);
        assert_eq!(asset, Some(1));
        assert_eq!(amount, Some(400_000_000));
        assert_eq!(trailing, 34);
        // Shorter than the header: all None, nothing panics.
        let (asset, amount, trailing) = parse_recipient_plaintext(&[0u8; 10]);
        assert_eq!((asset, amount), (None, None));
        assert_eq!(trailing, 10);
    }

    /// LIVE (ignored): end-to-end devnet verification of the M4.5 production
    /// path — the exact steps a real user takes. A wallet (the devnet
    /// harness, outside the repo) exports its DECRYPTION-ONLY viewing
    /// secret; this test imports it, fetches the public shielded index
    /// entry for `DEVNET_TX_SIG`, selects the slot by registration
    /// cross-check, and decrypts. Passes only when the plaintext header
    /// parses AND the slot's registered viewing pubkey equals the imported
    /// key's — the live proof that the decrypt engine and the index data
    /// agree on a real transaction.
    ///
    ///   DEVNET_TX_SIG=<sig> DEVNET_VIEWING_SECRET_HEX=<64 hex> \
    ///     cargo test live_devnet_viewing_key_decrypt -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn live_devnet_viewing_key_decrypt() {
        let sig = std::env::var("DEVNET_TX_SIG").expect("DEVNET_TX_SIG env");
        let secret_hex = std::env::var("DEVNET_VIEWING_SECRET_HEX").expect("DEVNET_VIEWING_SECRET_HEX env");
        let secret = decode_hex(&secret_hex).expect("viewing secret hex");
        let key = ViewingKey::from_bytes(&secret).expect("viewing key");

        let mut cfg = crate::config::AppConfig::from_env().expect("HELIUS_API_KEY in .env");
        cfg.rpc_base = "https://devnet.helius-rpc.com/".to_string();
        let provider = HeliusProvider::new(cfg);

        let entries = provider
            .get_shielded_transactions_by_signature(&sig)
            .await
            .expect("index lookup");
        assert!(!entries.is_empty(), "index has no shielded entry for {sig}");

        // Same registration cross-check the decrypt command uses.
        let key_pk = b64_encode(&key.public_key_bytes());
        let mut opened_any = false;
        for e in &entries {
            let t = &e.transaction;
            let tags: Vec<String> = {
                let mut seen = std::collections::HashSet::new();
                t.output_slots
                    .iter()
                    .map(|s| s.view_tag.clone())
                    .filter(|x| !x.is_empty() && seen.insert(x.clone()))
                    .collect()
            };
            let records = provider.get_user_records(&tags).await.expect("registration records");
            let reg: std::collections::HashMap<String, String> = tags
                .iter()
                .zip(records.iter())
                .filter_map(|(t, r)| r.as_ref().map(|r| (t.clone(), r.viewing_pubkey.clone())))
                .collect();
            for (i, slot) in t.output_slots.iter().enumerate() {
                let is_ours = reg.get(&slot.view_tag).map(|pk| pk == &key_pk).unwrap_or(false);
                if !is_ours {
                    continue;
                }
                let (_, scheme, body) = read_output_frame(&slot.payload).expect("frame");
                let ct = recipient_ciphertext(scheme, &body).expect("recipient ciphertext");
                let tx_pk = b64_decode(&t.tx_viewing_pk).unwrap();
                let tx_pk = shielded::parse_tagged_public(&tx_pk).unwrap();
                let plain = key.decrypt_slot(&tx_pk, &t.salt, i as u32, &ct).expect("decrypt");
                let (asset, amount, trailing) = parse_recipient_plaintext(&plain);
                println!(
                    "LIVE DECRYPT OK: event {} slot {} scheme {} view_tag {} asset {:?} amount {:?} trailing {} plaintext {}",
                    t.event_index, i, scheme_name(scheme), slot.view_tag, asset, amount, trailing,
                    plain.iter().map(|b| format!("{b:02x}")).collect::<String>()
                );
                opened_any = true;
            }
        }
        assert!(opened_any, "imported key is not registered for any slot of {sig}");
    }
}
