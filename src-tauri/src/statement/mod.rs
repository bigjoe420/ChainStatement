pub mod export;
pub mod periods;
pub mod receipt;

pub use export::*;
pub use periods::*;
pub use receipt::*;

use crate::ledger::LedgerEntry;
use serde::{Deserialize, Serialize};

/// A bank statement: one period, open/close balances, ledger rows.
/// Deserialize so the frontend can hand the viewed statement back for
/// export without recomputing (recompute would re-bill metered history).
#[derive(Debug, Clone, Serialize, Deserialize)]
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
