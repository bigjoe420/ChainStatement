pub mod export;
pub mod periods;

pub use export::*;
pub use periods::*;

use crate::ledger::LedgerEntry;
use serde::Serialize;

/// A bank statement: one period, open/close balances, ledger rows.
#[derive(Debug, Clone, Serialize)]
pub struct Statement {
    pub address: String,
    pub period: StatementPeriod,
    pub open_balance_sol: f64,
    pub close_balance_sol: f64,
    pub entries: Vec<LedgerEntry>,
    /// True when the ledger's first observed entry falls inside this
    /// period — the true open balance is then unobserved (activity before
    /// the fetched window is unknown). Surfaced honestly, never hidden.
    pub open_balance_partial: bool,
}
