use super::LedgerEntry;

/// Derive running SOL balances from the ledger itself — the way a bank
/// computes a statement from its books. The open balance of the earliest
/// observed period is implied by the first entry's post-balance.
///
/// Returns entries with `balance_after_sol` populated, oldest first.
pub fn derive_running_balances(mut entries: Vec<LedgerEntry>) -> Vec<LedgerEntry> {
    entries.sort_by_key(|e| (e.timestamp, e.slot));
    let mut running = 0.0f64;
    for e in &mut entries {
        running += e.amount_sol;
        e.balance_after_sol = running;
    }
    entries
}

/// Open/close balances for a statement period.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct PeriodBalances {
    pub open: f64,
    pub close: f64,
}

/// Compute open/close balances for a sorted ledger slice. `open` is the
/// balance before the first entry in the period (0 if the ledger starts
/// inside the period — the true open is then unobserved, which the UI
/// surfaces as an honest caveat).
pub fn period_balances(period_entries: &[LedgerEntry]) -> PeriodBalances {
    match (period_entries.first(), period_entries.last()) {
        (Some(first), Some(last)) => PeriodBalances {
            open: first.balance_after_sol - first.amount_sol,
            close: last.balance_after_sol,
        },
        _ => PeriodBalances { open: 0.0, close: 0.0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::{EntryKind, TokenDelta};

    fn entry(ts: i64, amount: f64) -> LedgerEntry {
        LedgerEntry {
            timestamp: ts,
            slot: ts as u64,
            signature: format!("sig-{ts}"),
            kind: EntryKind::TransferIn,
            description: "test".into(),
            amount_sol: amount,
            amount_tokens: Vec::<TokenDelta>::new(),
            fee_sol: 0.0,
            counterparty: None,
            ring_registered: None,
            balance_after_sol: 0.0,
        }
    }

    #[test]
    fn running_balances_accumulate() {
        let out = derive_running_balances(vec![entry(2, -1.5), entry(1, 10.0)]);
        assert_eq!(out[0].balance_after_sol, 10.0);
        assert_eq!(out[1].balance_after_sol, 8.5);
    }

    #[test]
    fn period_balances_open_close() {
        let out = derive_running_balances(vec![entry(1, 10.0), entry(2, -2.0)]);
        let pb = period_balances(&out);
        assert_eq!(pb.open, 0.0);
        assert_eq!(pb.close, 8.0);
    }
}
