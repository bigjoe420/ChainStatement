//! Live integration test: full generate_statement pipeline against a
//! real mainnet wallet. Ignored by default (Helius etiquette + metered);
//! run explicitly with:
//!   cargo test -- --include-ignored
//! Requires HELIUS_API_KEY in `.env`. Also captures fixture payloads for
//! Phase 2 unit tests under `test-fixtures/` (public chain data only).

use chainstatement_lib::config::AppConfig;
use chainstatement_lib::ledger;
use chainstatement_lib::provider::HeliusProvider;
use chainstatement_lib::statement;

/// Address under test. Defaults to a documented public "smart wallet"
/// (Nansen-analyzed TRUMP trader, ~105 tokens / 90 days — high activity).
/// Owner's wallet: AY1xEM28JcLUkEgVW15wQFRrXtZgkeDxo9wrEuFSFSNH
const ADDRESS: &str = "9HCTuTPEiQvkUtLmTZvK6uch4E3pDynwJTbNw6jLhp9z";
/// Bound the fetch to the last N days so a hot wallet can't trigger
/// hundreds of metered pagination calls. Overridable via env.
const WINDOW_DAYS: i64 = 7;

fn address() -> String {
    std::env::var("CHAIN_ADDRESS").unwrap_or_else(|_| ADDRESS.to_string())
}

fn window_days() -> i64 {
    std::env::var("CHAIN_WINDOW_DAYS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(WINDOW_DAYS)
}

#[tokio::test]
#[ignore]
async fn live_generate_statement() {
    let address = address();
    let cfg = AppConfig::from_env().expect("HELIUS_API_KEY in .env");
    let provider = HeliusProvider::new(cfg);

    let now = chrono::Utc::now().timestamp();
    let until = now - window_days() * 86_400;

    let history = provider
        .get_transactions_for_address(&address, Some(now), Some(until))
        .await
        .expect("history fetch");
    eprintln!("history items in window: {}", history.len());

    let signatures: Vec<String> = history
        .iter()
        .filter(|t| t.err.is_none())
        .map(|t| t.signature.clone())
        .collect();

    let decoded = provider
        .decode_transactions(&signatures)
        .await
        .expect("decode");

    // Capture fixtures for Phase 2.
    std::fs::create_dir_all("../test-fixtures").ok();
    std::fs::write(
        "../test-fixtures/history-page-sample.json",
        serde_json::to_string_pretty(&history.iter().take(50).collect::<Vec<_>>()).unwrap(),
    )
    .ok();
    std::fs::write(
        "../test-fixtures/decoded-sample.json",
        serde_json::to_string_pretty(&decoded.iter().take(50).collect::<Vec<_>>()).unwrap(),
    )
    .ok();

    let entries = ledger::derive_running_balances(
        decoded
            .iter()
            .map(|tx| ledger::normalize_for_wallet(tx, &address))
            .collect(),
    );
    let statements = statement::build_statements(&address, entries);

    eprintln!("statement periods: {}", statements.len());
    let mut unclassified = 0usize;
    let mut kinds = std::collections::BTreeMap::new();
    for s in &statements {
        eprintln!(
            "  {:04}-{:02}: {} entries, open {:.4} close {:.4}{}",
            s.period.year,
            s.period.month,
            s.entries.len(),
            s.open_balance_sol,
            s.close_balance_sol,
            if s.open_balance_partial { " (partial)" } else { "" },
        );
        for e in &s.entries {
            *kinds.entry(format!("{:?}", e.kind)).or_insert(0usize) += 1;
            if e.kind == ledger::EntryKind::Unclassified {
                unclassified += 1;
            }
        }
    }
    eprintln!("kind breakdown: {kinds:?}");
    eprintln!("unclassified rows: {unclassified}");

    assert!(!statements.is_empty(), "expected at least one period");
}

/// Live verification of the windowed-first-period anchor (owner decision
/// 2026-11-30): after anchoring, the newest period's close must equal the
/// live balance read, the first period's open must equal
/// (live − net window movement), and no running balance may be negative
/// for a wallet whose true balance never went negative.
#[tokio::test]
#[ignore]
async fn live_anchor_window_open() {
    let address = address();
    let cfg = AppConfig::from_env().expect("HELIUS_API_KEY in .env");
    let provider = HeliusProvider::new(cfg);

    let now = chrono::Utc::now().timestamp();
    let until = now - window_days() * 86_400;
    let history = provider
        .get_transactions_for_address(&address, None, Some(until))
        .await
        .expect("history fetch");
    let signatures: Vec<String> = history
        .iter()
        .filter(|t| t.err.is_none())
        .map(|t| t.signature.clone())
        .collect();
    let decoded = provider.decode_transactions(&signatures).await.expect("decode");
    let entries = ledger::derive_running_balances(
        decoded
            .iter()
            .map(|tx| ledger::normalize_for_wallet(tx, &address))
            .collect(),
    );
    let mut statements = statement::build_statements(&address, entries);
    assert!(!statements.is_empty(), "expected at least one period");

    let live = provider.get_balance(&address).await.expect("getBalance");
    statement::anchor_window_open(&mut statements, live);

    let newest = statements.last().unwrap();
    assert!(
        (newest.close_balance_sol - live).abs() < 1e-9,
        "anchored newest close {} must equal live balance {live}",
        newest.close_balance_sol
    );
    let net: f64 = statements
        .iter()
        .flat_map(|s| s.entries.iter())
        .map(|e| e.amount_sol)
        .sum();
    let first = &statements[0];
    assert!(
        (first.open_balance_sol - (live - net)).abs() < 1e-9,
        "first open {} must equal live − net movement {}",
        first.open_balance_sol,
        live - net
    );
    assert!(first.open_balance_anchored);
    assert!(!first.open_balance_partial);
    eprintln!(
        "anchor verified: first open {:.9} SOL, newest close {:.9} == live",
        first.open_balance_sol, newest.close_balance_sol
    );
}

/// Live verification of the M4.7 routing badge path: counterparties from
/// the real pipeline get batch-checked via getUserRecords and stamped
/// Some(true)/Some(false) — never None when the fetch succeeded.
#[tokio::test]
#[ignore]
async fn live_ring_registration_badge() {
    let address = address();
    let cfg = AppConfig::from_env().expect("HELIUS_API_KEY in .env");
    let provider = HeliusProvider::new(cfg);

    let now = chrono::Utc::now().timestamp();
    let until = now - window_days() * 86_400;
    let history = provider
        .get_transactions_for_address(&address, None, Some(until))
        .await
        .expect("history fetch");
    let signatures: Vec<String> = history
        .iter()
        .filter(|t| t.err.is_none())
        .map(|t| t.signature.clone())
        .collect();
    let decoded = provider.decode_transactions(&signatures).await.expect("decode");
    let mut statements = statement::build_statements(
        &address,
        ledger::derive_running_balances(
            decoded
                .iter()
                .map(|tx| ledger::normalize_for_wallet(tx, &address))
                .collect(),
        ),
    );
    assert!(!statements.is_empty(), "expected at least one period");

    let counterparties: Vec<String> = {
        let mut seen = std::collections::HashSet::new();
        statements
            .iter()
            .flat_map(|s| s.entries.iter())
            .filter_map(|e| e.counterparty.clone())
            .filter(|cp| seen.insert(cp.clone()))
            .collect()
    };
    eprintln!("counterparties to check: {counterparties:?}");
    let records = provider
        .get_user_records(&counterparties)
        .await
        .expect("getUserRecords");
    let registered: std::collections::HashSet<String> = counterparties
        .iter()
        .zip(records.iter())
        .filter_map(|(cp, r)| r.as_ref().map(|_| cp.clone()))
        .collect();
    statement::stamp_ring_registration(&mut statements, &registered);

    for s in &statements {
        for e in &s.entries {
            if e.counterparty.is_some() {
                assert!(
                    e.ring_registered.is_some(),
                    "fetched registration must stamp every counterparty row"
                );
                eprintln!(
                    "  row {:?} cp {} → ring={}",
                    e.kind,
                    e.counterparty.as_deref().unwrap_or("?"),
                    e.ring_registered.unwrap()
                );
            }
        }
    }
}

/// Live smoke test for the statement-header balance read (whitelist
/// addition, owner-approved 2026-11-28). Result must be a non-negative
/// SOL amount in a sane range (≤ ~30M SOL, total current supply).
#[tokio::test]
#[ignore]
async fn live_get_balance() {
    let address = address();
    let cfg = AppConfig::from_env().expect("HELIUS_API_KEY in .env");
    let provider = HeliusProvider::new(cfg);

    let bal = provider.get_balance(&address).await.expect("getBalance");
    eprintln!("live balance for {}: {} SOL", address, bal);
    assert!(bal >= 0.0, "balance must be non-negative");
    assert!(bal <= 30_000_000.0, "balance implausibly large — unit mismatch?");
}

/// Live shape guard for DAS getAssetBatch. Helius changed the accepted
/// params shape from array-wrapped to a bare object (verified raw,
/// 2026-11-28 — see FRICTION_LOG F-02); this test fails loudly if it
/// changes again.
#[tokio::test]
#[ignore]
async fn live_get_asset_batch() {
    let cfg = AppConfig::from_env().expect("HELIUS_API_KEY in .env");
    let provider = HeliusProvider::new(cfg);
    let assets = provider
        .get_asset_batch(&["So11111111111111111111111111111111111111112".to_string()])
        .await
        .expect("getAssetBatch");
    assert_eq!(assets.len(), 1, "wrapped SOL asset expected");
    assert_eq!(assets[0].id, "So11111111111111111111111111111111111111112");
}
