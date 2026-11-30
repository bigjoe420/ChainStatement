//! M2 fixture-driven ledger test suite (integration).
//!
//! - M2.1: normalization against captured live-API payloads
//!   (`decoded-sample.json`) and the schema-derived shape corpus
//!   (`decoded-shapes.json`).
//! - M2.2: balance derivation — open/close, exact month boundaries,
//!   year rollover, period continuity.
//! - M2.3: honest "unclassified on-chain activity" fallback rows —
//!   unknown activity is never dropped and never a black box.

use std::collections::HashMap;
use std::path::PathBuf;

use chainstatement_lib::ledger::{self, EntryKind, LedgerEntry, TokenDelta};
use chainstatement_lib::provider::DecodedTransaction;
use chainstatement_lib::statement;
use chrono::TimeZone;
use serde::Deserialize;

const OWNER: &str = "AY1xEM28JcLUkEgVW15wQFRrXtZgkeDxo9wrEuFSFSNH";

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-fixtures")
}

fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(fixture_dir().join(name))
        .unwrap_or_else(|e| panic!("read fixture {name}: {e}"))
}

fn assert_close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "expected {b}, got {a}");
}

#[derive(Deserialize)]
struct ShapeCorpus {
    #[allow(dead_code)]
    provenance: String,
    cases: Vec<ShapeCase>,
}

#[derive(Deserialize)]
struct ShapeCase {
    name: String,
    wallet: String,
    tx: DecodedTransaction,
}

fn load_shapes() -> ShapeCorpus {
    serde_json::from_str(&fixture_text("decoded-shapes.json"))
        .expect("decoded-shapes.json parses")
}

fn shape<'a>(corpus: &'a ShapeCorpus, name: &str) -> &'a ShapeCase {
    corpus
        .cases
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("shape {name} missing from corpus"))
}

fn norm(corpus: &ShapeCorpus, name: &str) -> LedgerEntry {
    let c = shape(corpus, name);
    ledger::normalize_for_wallet(&c.tx, &c.wallet)
}

fn entry(ts: i64, amount: f64) -> LedgerEntry {
    LedgerEntry {
        timestamp: ts,
        slot: ts as u64,
        signature: format!("sig-{ts}"),
        kind: EntryKind::TransferIn,
        description: "t".into(),
        amount_sol: amount,
        amount_tokens: Vec::<TokenDelta>::new(),
        fee_sol: 0.0,
        counterparty: None,
        ring_registered: None,
        balance_after_sol: 0.0,
    }
}

fn ts(y: i32, mo: u32, d: u32) -> i64 {
    chrono::Utc
        .with_ymd_and_hms(y, mo, d, 12, 0, 0)
        .single()
        .expect("valid date")
        .timestamp()
}

// --- M2.1 — normalization against fixtures -------------------------------

#[test]
fn live_owner_capture_normalizes_to_transfer_in_with_fee_folded() {
    let txs: Vec<DecodedTransaction> =
        serde_json::from_str(&fixture_text("decoded-sample.json")).unwrap();
    assert_eq!(txs.len(), 2, "owner capture has 2 txs");
    for tx in &txs {
        let e = ledger::normalize_for_wallet(tx, OWNER);
        assert_eq!(e.kind, EntryKind::TransferIn);
        // Receipt evidence survives: every row stays re-verifiable.
        assert_eq!(e.signature, tx.signature);
        assert_eq!(e.slot, tx.slot);
        assert_eq!(e.timestamp, tx.timestamp);
        let received: f64 = tx
            .native_transfers
            .iter()
            .filter(|nt| nt.to_user_account.as_deref() == Some(OWNER))
            .map(|nt| nt.amount / 1e9)
            .sum();
        assert_close(e.amount_sol, received - tx.fee as f64 / 1e9);
        assert!(e.description.contains("transferred"));
    }
}

#[test]
fn shape_corpus_classifies_every_case() {
    let corpus = load_shapes();
    let expected: [(&str, EntryKind); 11] = [
        ("native-sol-out", EntryKind::TransferOut),
        ("spl-token-in", EntryKind::TransferIn),
        ("spl-token-out", EntryKind::TransferOut),
        ("swap-typed", EntryKind::Swap),
        ("nft-sale-typed", EntryKind::NftSale),
        ("unknown-with-movement", EntryKind::Unclassified),
        ("fee-only-empty-decode", EntryKind::Fee),
        ("claims-movement-empty-lists", EntryKind::Unclassified),
        ("fee-payer-not-participant", EntryKind::Fee),
        ("unknown-absent-fee-payer", EntryKind::Fee),
        ("unknown-empty-description", EntryKind::Unclassified),
    ];
    assert_eq!(
        corpus.cases.len(),
        expected.len(),
        "corpus and expectation table must stay in sync"
    );
    for (name, kind) in expected {
        assert_eq!(norm(&corpus, name).kind, kind, "case {name}");
    }
}

#[test]
fn shape_corpus_amounts_are_exact() {
    let corpus = load_shapes();

    // 1.5 SOL out, fee folded as a debit.
    let e = norm(&corpus, "native-sol-out");
    assert_close(e.amount_sol, -(1.5 + 0.000005));
    assert_eq!(e.amount_tokens.len(), 0);

    // Pure SPL in: no native movement — only the fee touches SOL.
    let e = norm(&corpus, "spl-token-in");
    assert_close(e.amount_sol, -0.000005);
    assert_eq!(e.amount_tokens.len(), 1);
    assert_eq!(
        e.amount_tokens[0].mint,
        "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
    );
    assert_eq!(e.amount_tokens[0].symbol.as_deref(), Some("USDC"));
    assert_close(e.amount_tokens[0].amount, 250.0);

    // Symbol-less token transfer: mint-only fallback, negative delta.
    let e = norm(&corpus, "spl-token-out");
    assert_eq!(e.amount_tokens.len(), 1);
    assert_eq!(e.amount_tokens[0].symbol, None);
    assert_close(e.amount_tokens[0].amount, -75000.0);

    // Swap: SOL out plus token in on one row.
    let e = norm(&corpus, "swap-typed");
    assert_close(e.amount_sol, -(1.0 + 0.000005));
    assert_close(e.amount_tokens[0].amount, 220.0);

    // NFT sale: native in, fee folded.
    let e = norm(&corpus, "nft-sale-typed");
    assert_close(e.amount_sol, 12.5 - 0.000005);

    // Unknown type with ambiguous movement: net recorded honestly.
    let e = norm(&corpus, "unknown-with-movement");
    assert_close(e.amount_sol, 0.25 - 0.4 - 0.00001);

    // Fee-only rows: the fee IS the amount.
    for name in ["fee-only-empty-decode", "fee-payer-not-participant"] {
        let e = norm(&corpus, name);
        assert_close(e.amount_sol, -0.000005);
    }
}

// --- M2.2 — balance derivation, boundaries -----------------------------

#[test]
fn month_boundaries_are_exact_utc() {
    let last_sec_oct = chrono::Utc
        .with_ymd_and_hms(2026, 10, 31, 23, 59, 59)
        .single()
        .unwrap()
        .timestamp();
    let first_sec_nov = chrono::Utc
        .with_ymd_and_hms(2026, 11, 1, 0, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let entries = ledger::derive_running_balances(vec![
        entry(last_sec_oct, 1.0),
        entry(first_sec_nov, 1.0),
    ]);
    let stmts = statement::build_statements("w", entries);
    assert_eq!(stmts.len(), 2);
    assert_eq!((stmts[0].period.year, stmts[0].period.month), (2026, 10));
    assert_eq!((stmts[1].period.year, stmts[1].period.month), (2026, 11));
}

#[test]
fn year_rollover_groups_dec_and_jan() {
    let entries = ledger::derive_running_balances(vec![
        entry(ts(2026, 12, 15), 5.0),
        entry(ts(2027, 1, 10), -2.0),
    ]);
    let stmts = statement::build_statements("w", entries);
    assert_eq!(stmts.len(), 2);
    assert_eq!((stmts[0].period.year, stmts[0].period.month), (2026, 12));
    assert_eq!((stmts[1].period.year, stmts[1].period.month), (2027, 1));
}

#[test]
fn close_balance_equals_next_period_open() {
    let entries = ledger::derive_running_balances(vec![
        entry(ts(2026, 10, 5), 5.0),
        entry(ts(2026, 10, 20), -1.0),
        entry(ts(2026, 11, 5), -2.0),
        entry(ts(2026, 12, 5), -1.0),
    ]);
    let stmts = statement::build_statements("w", entries);
    assert_eq!(stmts.len(), 3);
    assert_eq!(stmts[0].close_balance_sol, 4.0);
    assert_eq!(stmts[1].open_balance_sol, 4.0);
    assert_eq!(stmts[1].close_balance_sol, 2.0);
    assert_eq!(stmts[2].open_balance_sol, 2.0);
    assert_eq!(stmts[2].close_balance_sol, 1.0);
}

#[test]
fn empty_ledger_yields_no_statements() {
    assert!(statement::build_statements("w", vec![]).is_empty());
}

#[test]
fn unsorted_input_does_not_split_a_month() {
    // build_statements must sort defensively: shuffled rows from one
    // month must still produce ONE October period, not two.
    let mut entries = vec![
        entry(ts(2026, 10, 25), 2.0),
        entry(ts(2026, 11, 2), 1.0),
        entry(ts(2026, 10, 5), 5.0),
    ];
    // Derive balances (which sorts) on a clone to set balance_after,
    // then hand the ORIGINAL shuffled order to build_statements.
    // Match by timestamp — a positional zip would pair shuffled[i] with
    // sorted[i] and assign the wrong balances.
    let derived = ledger::derive_running_balances(entries.clone());
    let by_ts: HashMap<i64, f64> = derived
        .iter()
        .map(|e| (e.timestamp, e.balance_after_sol))
        .collect();
    for e in &mut entries {
        e.balance_after_sol = by_ts[&e.timestamp];
    }
    let stmts = statement::build_statements("w", entries);
    assert_eq!(stmts.len(), 2, "one Oct period + one Nov period");
    assert_eq!(stmts[0].entries.len(), 2, "both Oct rows in ONE period");
}

#[test]
fn partial_flag_contract() {
    // Direct contract test with hand-set balance_after_sol values:
    // first period with an unobserved open -> partial; a LATER period
    // with nonzero open -> NOT partial (balance carried over is normal).
    let mut oct = entry(ts(2026, 10, 5), 5.0);
    oct.balance_after_sol = 10.0; // open = 5 — unobserved pre-window activity
    let mut nov = entry(ts(2026, 11, 5), 1.0);
    nov.balance_after_sol = 11.0; // open = 10 — normal carry-over
    let stmts = statement::build_statements("w", vec![oct, nov]);
    assert!(stmts[0].open_balance_partial, "first period open is unobserved");
    assert!(!stmts[1].open_balance_partial, "carried open is not partial");
}

#[test]
fn derived_pipeline_first_period_opens_at_zero() {
    // Pins current behavior: derive_running_balances starts the ledger at
    // 0, so the first period always opens at exactly 0 and the partial
    // flag never fires through the real pipeline. The true pre-window
    // balance is unobserved on a windowed fetch — surfacing that caveat
    // is a product decision recorded in PROGRESS.md, not silent here.
    let entries = ledger::derive_running_balances(vec![entry(ts(2026, 10, 5), 5.0)]);
    let stmts = statement::build_statements("w", entries);
    assert_eq!(stmts[0].open_balance_sol, 0.0);
    assert!(!stmts[0].open_balance_partial);
}

// --- M2.3 — honest unclassified fallback ---------------------------------

#[test]
fn unknown_activity_survives_the_full_pipeline() {
    let corpus = load_shapes();
    let entries: Vec<LedgerEntry> = corpus
        .cases
        .iter()
        .map(|c| ledger::normalize_for_wallet(&c.tx, &c.wallet))
        .collect();
    let n = entries.len();

    let stmts = statement::build_statements(OWNER, ledger::derive_running_balances(entries));
    let total: usize = stmts.iter().map(|s| s.entries.len()).sum();
    assert_eq!(total, n, "no row silently dropped across the pipeline");

    // Every row keeps its receipt evidence after grouping + balancing.
    for s in &stmts {
        for e in &s.entries {
            assert!(!e.signature.is_empty(), "signature present");
            assert!(e.slot > 0, "slot present");
            assert!(e.timestamp > 0, "timestamp present");
        }
    }

    // The unknown-with-movement case is present, Unclassified, with its
    // movement intact — an honest row, not a silent drop.
    let sig = &shape(&corpus, "unknown-with-movement").tx.signature;
    let row = stmts
        .iter()
        .flat_map(|s| s.entries.iter())
        .find(|e| &e.signature == sig)
        .expect("unknown-activity row present");
    assert_eq!(row.kind, EntryKind::Unclassified);
    assert_close(row.amount_sol, 0.25 - 0.4 - 0.00001);
}

#[test]
fn empty_description_renders_honest_text() {
    let corpus = load_shapes();
    let e = norm(&corpus, "unknown-empty-description");
    assert_eq!(e.kind, EntryKind::Unclassified);
    assert_eq!(e.description, "Unclassified on-chain activity");
}

#[test]
fn f01_regression_claims_movement_empty_lists_never_becomes_phantom_fee() {
    let corpus = load_shapes();
    let e = norm(&corpus, "claims-movement-empty-lists");
    assert_eq!(e.kind, EntryKind::Unclassified);
    // The fee is still folded into the amount — the row is honest about
    // its only provable impact while saying "we could not decode this".
    assert_close(e.amount_sol, -0.000005);
}
