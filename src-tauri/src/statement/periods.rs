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
            }
        })
        .collect()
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
}
