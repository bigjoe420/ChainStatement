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

const ADDRESS: &str = "AY1xEM28JcLUkEgVW15wQFRrXtZgkeDxo9wrEuFSFSNH";
/// Bound the fetch to the last 90 days so a hot wallet can't trigger
/// hundreds of metered pagination calls.
const WINDOW_DAYS: i64 = 90;

#[tokio::test]
#[ignore]
async fn live_generate_statement() {
    let cfg = AppConfig::from_env().expect("HELIUS_API_KEY in .env");
    let provider = HeliusProvider::new(cfg);

    let now = chrono::Utc::now().timestamp();
    let until = now - WINDOW_DAYS * 86_400;

    let history = provider
        .get_transactions_for_address(ADDRESS, Some(now), Some(until))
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
        serde_json::to_string_pretty(&history.iter().take(20).collect::<Vec<_>>()).unwrap(),
    )
    .ok();
    std::fs::write(
        "../test-fixtures/decoded-sample.json",
        serde_json::to_string_pretty(&decoded.iter().take(20).collect::<Vec<_>>()).unwrap(),
    )
    .ok();

    let entries = ledger::derive_running_balances(
        decoded
            .iter()
            .map(|tx| ledger::normalize_for_wallet(tx, ADDRESS))
            .collect(),
    );
    let statements = statement::build_statements(ADDRESS, entries);

    eprintln!("statement periods: {}", statements.len());
    let mut unclassified = 0usize;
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
        unclassified += s
            .entries
            .iter()
            .filter(|e| e.kind == ledger::EntryKind::Unclassified)
            .count();
    }
    eprintln!("unclassified rows: {unclassified}");

    assert!(!statements.is_empty(), "expected at least one period");
}
