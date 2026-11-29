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
