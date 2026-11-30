//! Tauri IPC endpoints. Read-oriented by design: the only inputs are a
//! public address and period filters. No write paths exist.

use tauri::State;

use crate::config::AppConfig;
use crate::demo;
use crate::ledger;
use crate::provider::{DecodedTransaction, HeliusProvider};
use crate::statement::{self, Statement};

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
