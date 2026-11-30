use chrono::{DateTime, Datelike, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::ledger::LedgerEntry;

use super::Statement;

/// A calendar-month statement period.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct StatementPeriod {
    pub year: i32,
    pub month: u32,
}

impl StatementPeriod {
    pub fn from_timestamp(ts: i64) -> Option<Self> {
        let dt = DateTime::<Utc>::from_timestamp(ts, 0)?;
        Some(Self {
            year: dt.year(),
            month: dt.month(),
        })
    }

    pub fn start_unix(&self) -> i64 {
        Utc.with_ymd_and_hms(self.year, self.month, 1, 0, 0, 0)
            .single()
            .map(|d| d.timestamp())
            .unwrap_or(0)
    }

    pub fn next(&self) -> Self {
        if self.month == 12 {
            Self { year: self.year + 1, month: 1 }
        } else {
            Self { year: self.year, month: self.month + 1 }
        }
    }
}

/// Group a ledger into monthly statements with open/close balances.
/// Sorts defensively by (timestamp, slot): grouping must not silently split
/// one month into two periods just because a caller handed in unsorted
/// rows. (The real pipeline derives running balances first, which sorts —
/// this makes the contract hold regardless.)
pub fn build_statements(
    address: &str,
    mut entries: Vec<LedgerEntry>,
) -> Vec<Statement> {
    entries.sort_by_key(|e| (e.timestamp, e.slot));
    let mut by_period: Vec<(StatementPeriod, Vec<LedgerEntry>)> = Vec::new();
    for e in entries {
        let Some(p) = StatementPeriod::from_timestamp(e.timestamp) else {
            continue;
        };
        match by_period.last_mut() {
            Some((last_p, rows)) if *last_p == p => rows.push(e),
            _ => by_period.push((p, vec![e])),
        }
    }

    by_period
        .into_iter()
        .enumerate()
        .map(|(i, (period, rows))| {
            let pb = crate::ledger::period_balances(&rows);
            // The "partial" caveat only means something for the FIRST
            // period: the ledger may start mid-month. Later periods open
            // at whatever the wallet held — a nonzero open balance there
            // is normal, not a window artifact (bug found live with a
            // 25-period wallet, 2026-11-28).
            let partial = i == 0 && pb.open != 0.0;
            Statement {
                address: address.to_string(),
                period,
                open_balance_sol: pb.open,
                close_balance_sol: pb.close,
                entries: rows,
                open_balance_partial: partial,
                open_balance_anchored: false,
            }
        })
        .collect()
}

/// Stamp `ring_registered` on every entry whose counterparty's Privacy
/// Rings registration is known (M4.7 routing badge). `registered` is the
/// set of ring-registered owners as of the fetch — Some(true)/Some(false)
/// mean "checked"; counterparties absent from the call stay None
/// (unknown), so a failed registration fetch yields NO badges rather than
/// wrong ones. Demo bundles never call this: honest absence.
pub fn stamp_ring_registration(statements: &mut [Statement], registered: &std::collections::HashSet<String>) {
    for s in statements.iter_mut() {
        for e in &mut s.entries {
            if let Some(cp) = &e.counterparty {
                e.ring_registered = Some(registered.contains(cp));
            }
        }
    }
}

/// Anchor a windowed statement set to an observed on-chain balance.
///
/// A windowed fetch derives running balances from a synthetic zero at the
/// window cut, so the first period's open is 0 regardless of what the
/// wallet actually held — the bug that rendered NEGATIVE running balances
/// for any wallet with pre-window funds (owner decision 2026-11-30: fix).
/// The fix is the bank's own move: the statement knows the balance NOW
/// (one live read), the ledger knows every movement IN the window, so the
/// true window open = observed_now − net_window_movement. Shifting every
/// balance by that offset makes every open/close/running balance exact —
/// the first period opens where the previous (unfetched) month left off,
/// exactly like page one of a real bank statement.
///
/// `observed_balance_sol` MUST be a balance read at (or after) the window
/// end — `generate_statement` fetches it after pagination, demo bundles
/// use their captured snapshot balance. Callers must NOT use this for a
/// window bounded in the past (`before` set): the anchor would be wrong.
///
/// Idempotent: anchoring again with the same observed value is a no-op
/// (offset 0). Returns false (no-op) for an empty statement set.
pub fn anchor_window_open(statements: &mut [Statement], observed_balance_sol: f64) -> bool {
    let Some(last) = statements.last() else {
        return false;
    };
    let offset = observed_balance_sol - last.close_balance_sol;
    for s in statements.iter_mut() {
        s.open_balance_sol += offset;
        s.close_balance_sol += offset;
        for e in &mut s.entries {
            e.balance_after_sol += offset;
        }
        // The open is now observed, not partial. (An UNANCHORED windowed
        // statement whose balance read failed stays partial — the caller
        // sets that flag; here we only clear it.)
        s.open_balance_partial = false;
        s.open_balance_anchored = true;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::{EntryKind, TokenDelta};

    fn entry(ts: i64, amount: f64) -> LedgerEntry {
        LedgerEntry {
            timestamp: ts,
            slot: 1,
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

    #[test]
    fn groups_by_calendar_month() {
        use chrono::{TimeZone, Utc};
        // Real boundary: 2026-10-31 12:00 UTC and 2026-11-01 12:00 UTC.
        let oct = Utc.with_ymd_and_hms(2026, 10, 31, 12, 0, 0).unwrap().timestamp();
        let nov = Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap().timestamp();
        let entries = crate::ledger::derive_running_balances(vec![
            entry(oct, 5.0),
            entry(nov, -2.0),
        ]);
        let stmts = build_statements("wallet", entries);
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0].period.month, 10);
        assert_eq!(stmts[1].period.month, 11);
        assert_eq!(stmts[1].open_balance_sol, 5.0);
        assert_eq!(stmts[1].close_balance_sol, 3.0);
    }

    fn windowed_two_periods() -> Vec<Statement> {
        use chrono::{TimeZone, Utc};
        let oct = Utc.with_ymd_and_hms(2026, 10, 31, 12, 0, 0).unwrap().timestamp();
        let nov = Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap().timestamp();
        // Derived from a synthetic zero at the window cut: closes 5, 3 —
        // the classic windowed statement whose first open is a lie.
        let entries = crate::ledger::derive_running_balances(vec![
            entry(oct, 5.0),
            entry(nov, -2.0),
        ]);
        build_statements("wallet", entries)
    }

    #[test]
    fn anchor_makes_first_open_exact_and_shifts_every_balance() {
        let mut stmts = windowed_two_periods();
        assert!(!stmts[0].open_balance_anchored);
        let anchored = anchor_window_open(&mut stmts, 10.0);
        assert!(anchored);
        // offset = observed(10) - derived last close(3) = 7
        assert_eq!(stmts[0].open_balance_sol, 7.0);
        assert_eq!(stmts[0].close_balance_sol, 12.0);
        assert_eq!(stmts[1].open_balance_sol, 12.0);
        assert_eq!(stmts[1].close_balance_sol, 10.0);
        for s in &stmts {
            assert!(s.open_balance_anchored, "every period marked anchored");
            assert!(!s.open_balance_partial, "anchored open is not partial");
        }
        // Running balances shifted too — no negative artifacts anywhere.
        let first_after = stmts[0].entries[0].balance_after_sol;
        assert_eq!(first_after, 12.0);
        assert!(stmts.iter().flat_map(|s| s.entries.iter()).all(|e| e.balance_after_sol > 0.0));
    }

    #[test]
    fn anchor_is_idempotent() {
        let mut stmts = windowed_two_periods();
        anchor_window_open(&mut stmts, 10.0);
        let snapshot = format!("{:?}", stmts);
        assert!(anchor_window_open(&mut stmts, 10.0));
        assert_eq!(snapshot, format!("{:?}", stmts), "second anchor is a no-op");
    }

    #[test]
    fn anchor_observed_equal_to_derived_needs_no_shift() {
        let mut stmts = windowed_two_periods(); // last close 3.0
        assert!(anchor_window_open(&mut stmts, 3.0));
        assert_eq!(stmts[0].open_balance_sol, 0.0);
        assert!(stmts.iter().all(|s| s.open_balance_anchored));
    }

    #[test]
    fn anchor_empty_statement_set_is_a_no_op() {
        let mut stmts: Vec<Statement> = Vec::new();
        assert!(!anchor_window_open(&mut stmts, 1.0));
    }

    #[test]
    fn stamp_marks_checked_counterparties_and_leaves_unknowns_none() {
        let mut stmts = windowed_two_periods();
        // Give the two rows counterparties first.
        stmts[0].entries[0].counterparty = Some("ringUser11111111111111111111111111111111".into());
        stmts[1].entries[0].counterparty = Some("plainUser2222222222222222222222222222222".into());
        let mut registered = std::collections::HashSet::new();
        registered.insert("ringUser11111111111111111111111111111111".to_string());
        stamp_ring_registration(&mut stmts, &registered);
        assert_eq!(stmts[0].entries[0].ring_registered, Some(true));
        assert_eq!(stmts[1].entries[0].ring_registered, Some(false));

        // A successful fetch with zero registered marks Some(false) —
        // "checked, public". (A FAILED fetch never calls stamp at all, so
        // rows stay None — that path is the command layer's contract.)
        let mut fresh = windowed_two_periods();
        fresh[0].entries[0].counterparty = Some("x".into());
        stamp_ring_registration(&mut fresh, &std::collections::HashSet::new());
        assert_eq!(fresh[0].entries[0].ring_registered, Some(false));
    }
}
