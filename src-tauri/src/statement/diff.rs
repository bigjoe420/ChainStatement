//! M4.1 — statement diff between two periods.
//!
//! Pure reconciliation over two [`Statement`]s for the same wallet. Rows are
//! keyed by signature (the receipt anchor — every ledger row is receipt-linked
//! by construction), so the diff answers the question a bank customer asks:
//! "what does my statement for period B say that period A didn't?" New rows
//! appear as the fetched window grows or the chain advances; classified rows
//! can improve (kind/description upgrades, ring registration arriving) — the
//! changed bucket surfaces that drift field by field, never as a silent
//! overwrite.

use crate::ledger::{EntryKind, LedgerEntry};

use super::{Statement, StatementPeriod};

#[derive(Debug, Clone, serde::Serialize)]
pub struct PeriodRef {
    pub year: i32,
    pub month: u32,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DiffRow {
    pub signature: String,
    pub timestamp: i64,
    pub kind: EntryKind,
    pub description: String,
    pub amount_sol: f64,
    pub counterparty: Option<String>,
    pub ring_registered: Option<bool>,
    pub balance_after_sol: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FieldChange {
    pub field: &'static str,
    pub left: String,
    pub right: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ChangedRow {
    pub signature: String,
    pub timestamp: i64,
    pub description: String,
    pub changes: Vec<FieldChange>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StatementDiff {
    pub left: PeriodRef,
    pub right: PeriodRef,
    /// In `right` but not `left` — new on-chain activity (or a window that
    /// now reaches further back).
    pub added: Vec<DiffRow>,
    /// In `left` but not `right` — should be rare on an append-only chain;
    /// surfaces as an honest signal, not an error.
    pub removed: Vec<DiffRow>,
    /// Same signature, different content — classification or registration
    /// drift between two generations of the statement.
    pub changed: Vec<ChangedRow>,
    pub unchanged: usize,
    pub left_close_balance_sol: f64,
    pub right_close_balance_sol: f64,
    pub balance_delta_sol: f64,
}

fn period_ref(p: &StatementPeriod) -> PeriodRef {
    PeriodRef {
        year: p.year,
        month: p.month,
    }
}

fn diff_row(e: &LedgerEntry) -> DiffRow {
    DiffRow {
        signature: e.signature.clone(),
        timestamp: e.timestamp,
        kind: e.kind,
        description: e.description.clone(),
        amount_sol: e.amount_sol,
        counterparty: e.counterparty.clone(),
        ring_registered: e.ring_registered,
        balance_after_sol: e.balance_after_sol,
    }
}

/// f64 amounts derive from the same decode pipeline, but compare with an
/// epsilon anyway — a diff tool that false-positives on float noise is worse
/// than useless, it trains the user to ignore it.
fn f64_changed(a: f64, b: f64) -> bool {
    (a - b).abs() > 1e-9
}

fn fmt_opt(v: &Option<String>) -> String {
    v.clone().unwrap_or_else(|| "—".to_string())
}

/// Field-by-field drift for one shared signature. Empty = truly identical.
fn entry_changes(left: &LedgerEntry, right: &LedgerEntry) -> Vec<FieldChange> {
    let mut changes = Vec::new();
    if left.kind != right.kind {
        changes.push(FieldChange {
            field: "kind",
            left: format!("{:?}", left.kind),
            right: format!("{:?}", right.kind),
        });
    }
    if left.timestamp != right.timestamp {
        changes.push(FieldChange {
            field: "timestamp",
            left: left.timestamp.to_string(),
            right: right.timestamp.to_string(),
        });
    }
    if left.description != right.description {
        changes.push(FieldChange {
            field: "description",
            left: left.description.clone(),
            right: right.description.clone(),
        });
    }
    if f64_changed(left.amount_sol, right.amount_sol) {
        changes.push(FieldChange {
            field: "amount_sol",
            left: format!("{:.9}", left.amount_sol),
            right: format!("{:.9}", right.amount_sol),
        });
    }
    if left.counterparty != right.counterparty {
        changes.push(FieldChange {
            field: "counterparty",
            left: fmt_opt(&left.counterparty),
            right: fmt_opt(&right.counterparty),
        });
    }
    if left.ring_registered != right.ring_registered {
        changes.push(FieldChange {
            field: "ring_registered",
            left: format!("{:?}", left.ring_registered),
            right: format!("{:?}", right.ring_registered),
        });
    }
    if f64_changed(left.balance_after_sol, right.balance_after_sol) {
        changes.push(FieldChange {
            field: "balance_after_sol",
            left: format!("{:.9}", left.balance_after_sol),
            right: format!("{:.9}", right.balance_after_sol),
        });
    }
    changes
}

pub fn diff_statements(left: &Statement, right: &Statement) -> StatementDiff {
    let mut left_by_sig: std::collections::HashMap<&str, &LedgerEntry> =
        std::collections::HashMap::with_capacity(left.entries.len());
    for e in &left.entries {
        left_by_sig.insert(e.signature.as_str(), e);
    }

    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut unchanged = 0usize;
    let mut seen = std::collections::HashSet::with_capacity(right.entries.len());

    for e in &right.entries {
        if !seen.insert(e.signature.as_str()) {
            // The ledger pipeline guarantees signature uniqueness; a duplicate
            // here means the input statement was hand-built. Skip rather than
            // double-count — the diff summarizes statements, it doesn't audit
            // them.
            continue;
        }
        match left_by_sig.get(e.signature.as_str()) {
            None => added.push(diff_row(e)),
            Some(l) => {
                let changes = entry_changes(l, e);
                if changes.is_empty() {
                    unchanged += 1;
                } else {
                    changed.push(ChangedRow {
                        signature: e.signature.clone(),
                        timestamp: e.timestamp,
                        description: e.description.clone(),
                        changes,
                    });
                }
            }
        }
    }

    let right_sigs: std::collections::HashSet<&str> =
        right.entries.iter().map(|e| e.signature.as_str()).collect();
    let mut removed: Vec<DiffRow> = left
        .entries
        .iter()
        .filter(|e| !right_sigs.contains(e.signature.as_str()))
        .map(diff_row)
        .collect();

    // Statement order is chronological; keep both sides that way.
    added.sort_by_key(|r| r.timestamp);
    removed.sort_by_key(|r| r.timestamp);
    changed.sort_by_key(|r| r.timestamp);

    StatementDiff {
        left: period_ref(&left.period),
        right: period_ref(&right.period),
        added,
        removed,
        changed,
        unchanged,
        left_close_balance_sol: left.close_balance_sol,
        right_close_balance_sol: right.close_balance_sol,
        balance_delta_sol: right.close_balance_sol - left.close_balance_sol,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::EntryKind;

    fn entry(
        sig: &str,
        ts: i64,
        amount: f64,
        description: &str,
        ring: Option<bool>,
    ) -> LedgerEntry {
        LedgerEntry {
            timestamp: ts,
            slot: 0,
            signature: sig.to_string(),
            kind: EntryKind::TransferIn,
            description: description.to_string(),
            amount_sol: amount,
            amount_tokens: Vec::new(),
            fee_sol: 0.0,
            counterparty: None,
            ring_registered: ring,
            balance_after_sol: 0.0,
        }
    }

    fn statement(year: i32, month: u32, entries: Vec<LedgerEntry>) -> Statement {
        Statement {
            address: "11111111111111111111111111111111".to_string(),
            period: StatementPeriod { year, month },
            open_balance_sol: 0.0,
            close_balance_sol: entries.iter().map(|e| e.amount_sol).sum(),
            entries,
            open_balance_partial: false,
            open_balance_anchored: false,
        }
    }

    #[test]
    fn disjoint_periods_are_all_added_and_removed() {
        let a = statement(
            2026,
            9,
            vec![entry("sigA1", 100, 1.0, "one", None), entry("sigA2", 200, 2.0, "two", None)],
        );
        let b = statement(2026, 10, vec![entry("sigB1", 300, 3.0, "three", None)]);
        let d = diff_statements(&a, &b);
        assert_eq!(d.added.len(), 1);
        assert_eq!(d.removed.len(), 2);
        assert!(d.changed.is_empty());
        assert_eq!(d.unchanged, 0);
        assert!((d.balance_delta_sol - (3.0 - 3.0)).abs() < 1e-9);
    }

    #[test]
    fn same_period_regenerated_is_unchanged() {
        let a = statement(
            2026,
            10,
            vec![
                entry("sig1", 100, 1.0, "transfer", None),
                entry("sig2", 200, -0.5, "fee", None),
            ],
        );
        let b = a.clone();
        let d = diff_statements(&a, &b);
        assert!(d.added.is_empty());
        assert!(d.removed.is_empty());
        assert!(d.changed.is_empty());
        assert_eq!(d.unchanged, 2);
    }

    #[test]
    fn late_window_adds_rows_and_keeps_shared_ones() {
        let mut b_entries = vec![
            entry("sig1", 100, 1.0, "transfer", None),
            entry("sig2", 200, 2.0, "new activity", None),
        ];
        let a = statement(2026, 10, vec![b_entries[0].clone()]);
        b_entries[0].balance_after_sol = 1.0; // same tx, balance column corrected
        let b = statement(2026, 10, b_entries);
        let d = diff_statements(&a, &b);
        assert_eq!(d.added.len(), 1);
        assert_eq!(d.added[0].signature, "sig2");
        assert_eq!(d.changed.len(), 1);
        assert_eq!(d.changed[0].signature, "sig1");
        assert!(d.changed[0]
            .changes
            .iter()
            .any(|c| c.field == "balance_after_sol"));
    }

    #[test]
    fn classification_and_ring_drift_surface_field_by_field() {
        let a = statement(
            2026,
            10,
            vec![entry("sig1", 100, 1.0, "unclassified inflow", None)],
        );
        let b = statement(
            2026,
            10,
            vec![entry("sig1", 100, 1.0, "Transfer in", Some(true))],
        );
        let d = diff_statements(&a, &b);
        assert_eq!(d.changed.len(), 1);
        let fields: Vec<&str> = d.changed[0].changes.iter().map(|c| c.field).collect();
        assert!(fields.contains(&"description"));
        assert!(fields.contains(&"ring_registered"));
        assert!(!fields.contains(&"amount_sol"));
    }

    #[test]
    fn float_noise_is_not_a_change() {
        let a = statement(2026, 10, vec![entry("sig1", 100, 0.1 + 0.2, "x", None)]);
        let b = statement(2026, 10, vec![entry("sig1", 100, 0.3, "x", None)]);
        let d = diff_statements(&a, &b);
        assert_eq!(d.unchanged, 1, "1e-16 float wobble must not flag a change");
    }
}
