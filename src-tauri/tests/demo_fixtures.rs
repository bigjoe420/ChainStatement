//! Demo fixture regeneration (M3.3).
//!
//! The committed JSON files under `src-tauri/demo-fixtures/` are GENERATED
//! ARTIFACTS embedded into the binary by `src/demo.rs`. Regenerate with:
//!
//!   cargo test --test demo_fixtures -- --include-ignored
//!
//! - `regen_devnet_fixture` — OFFLINE: re-homes the live-verified shape
//!   corpus onto a demo address. Always safe to run, zero cost.
//! - `regen_sample_fixture` — LIVE + metered: 90-day window on the
//!   documented sample wallet. Decode cache makes repeat regeneration
//!   cheap; still, run it deliberately (Helius etiquette), then commit
//!   the result so demos never need the network again.
//!
//! The normal (non-ignored) suite guards the embedded fixtures in
//! `demo::tests::both_demo_fixtures_embed_and_parse` — period accounting
//! consistency, provenance presence, header balance = newest close.

use std::collections::HashSet;
use std::path::PathBuf;

use chainstatement_lib::commands::statements_from_decoded;
use chainstatement_lib::config::AppConfig;
use chainstatement_lib::demo::DemoBundle;
use chainstatement_lib::provider::HeliusProvider;
use chainstatement_lib::provider::DecodedTransaction;

/// The owner wallet appears throughout the shape corpus as the viewpoint
/// address; the fixture re-homes it onto an obviously-demo address.
const OWNER: &str = "AY1xEM28JcLUkEgVW15wQFRrXtZgkeDxo9wrEuFSFSNH";
/// Base58, 40 chars, no 0/O/I/l. Synthetic — never a real account.
const DEMO_ADDR: &str = "Demo7kRzXhX4v2QpN9mLwE3cT5bY8aU1dF6gH4jK";

/// Documented public sample wallet (Nansen-analyzed, ~105 tokens/90 days
/// at selection time). Same default as `tests/live_statement.rs`; override
/// with CHAIN_ADDRESS. Lesson from 2026-11-28: pick the sample by RECENCY
/// of activity, not fame.
const SAMPLE_ADDRESS: &str = "9HCTuTPEiQvkUtLmTZvK6uch4E3pDynwJTbNw6jLhp9z";

fn src_tauri_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn write_bundle(file: &str, bundle: &DemoBundle) {
    let dir = src_tauri_dir().join("demo-fixtures");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, serde_json::to_string_pretty(bundle).unwrap()).unwrap();
    eprintln!("wrote {} ({} periods)", path.display(), bundle.statements.len());
}

#[test]
#[ignore]
fn regen_devnet_fixture() {
    // Re-home both fixture sources onto the demo address with a plain
    // string replace — the viewpoint address only ever appears as an
    // address in these files.
    let shapes_raw = std::fs::read_to_string(
        src_tauri_dir().join("../test-fixtures/decoded-shapes.json"),
    )
    .unwrap()
    .replace(OWNER, DEMO_ADDR);
    let shapes: serde_json::Value = serde_json::from_str(&shapes_raw).unwrap();
    let mut txs: Vec<DecodedTransaction> = shapes["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| serde_json::from_value(c["tx"].clone()).unwrap())
        .collect();

    let owner_raw = std::fs::read_to_string(
        src_tauri_dir().join("../test-fixtures/decoded-sample.json"),
    )
    .unwrap()
    .replace(OWNER, DEMO_ADDR);
    let owner_txs: Vec<DecodedTransaction> = serde_json::from_str(&owner_raw).unwrap();
    txs.extend(owner_txs);

    let statements =
        statements_from_decoded(DEMO_ADDR, &txs, &std::collections::HashMap::new());
    assert!(statements.len() >= 3, "corpus spans Oct–Dec: 3+ periods");

    let bundle = DemoBundle {
        label: "Devnet fixture".into(),
        network: "devnet".into(),
        address: DEMO_ADDR.into(),
        balance_sol: statements.last().unwrap().close_balance_sol,
        captured_at_unix: chrono::Utc::now().timestamp(),
        provenance: "Synthetic devnet fixture — the live-verified shape corpus \
                     (test-fixtures/decoded-shapes.json) plus the owner-wallet \
                     capture, re-homed onto a demo address. Generated offline; \
                     no network calls."
            .into(),
        statements,
    };
    write_bundle("devnet.json", &bundle);
}

#[tokio::test]
#[ignore]
async fn regen_sample_fixture() {
    let address = std::env::var("CHAIN_ADDRESS").unwrap_or_else(|_| SAMPLE_ADDRESS.to_string());
    let window_days: i64 = std::env::var("CHAIN_WINDOW_DAYS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(90);
    let cfg = AppConfig::from_env().expect("HELIUS_API_KEY in .env");
    let provider = HeliusProvider::new(cfg);

    let now = chrono::Utc::now().timestamp();
    let until = now - window_days * 86_400;

    let history = provider
        .get_transactions_for_address(&address, Some(now), Some(until))
        .await
        .expect("history fetch");
    let signatures: Vec<String> = history
        .iter()
        .filter(|t| t.err.is_none())
        .map(|t| t.signature.clone())
        .collect();
    let decoded = provider
        .decode_transactions(&signatures)
        .await
        .expect("decode");

    // DAS symbol enrichment — identical to the live command path.
    let mut known = HashSet::new();
    let mut unknown = Vec::new();
    for tx in &decoded {
        for tt in &tx.token_transfers {
            if tt.symbol.is_none() && known.insert(tt.mint.clone()) {
                unknown.push(tt.mint.clone());
            }
        }
    }
    let assets = provider.get_asset_batch(&unknown).await.expect("getAssetBatch");
    let meta: std::collections::HashMap<String, (Option<String>, Option<u8>)> = assets
        .into_iter()
        .map(|a| {
            let info = a.token_info;
            (
                a.id,
                (
                    info.as_ref().and_then(|i| i.symbol.clone()),
                    info.as_ref().and_then(|i| i.decimals),
                ),
            )
        })
        .collect();

    let statements = statements_from_decoded(&address, &decoded, &meta);
    assert!(!statements.is_empty());
    let balance = provider.get_balance(&address).await.expect("getBalance");

    let bundle = DemoBundle {
        label: "Mainnet sample".into(),
        network: "mainnet-beta".into(),
        address: address.clone(),
        balance_sol: balance,
        captured_at_unix: now,
        provenance: format!(
            "Live snapshot of the documented public sample wallet ({address}), \
             last-{window_days}-day window, decode-cache-backed. Regenerated \
             only via regen_sample_fixture; demos read this file, never the network."
        ),
        statements,
    };
    write_bundle("sample.json", &bundle);
}
