pub mod balance;
pub mod normalize;

pub use balance::*;
pub use normalize::*;

/// A single, typed statement line — the atom of a bank statement.
///
/// Every field is evidence: the row can be re-verified on-chain from
/// `signature` + `slot`, and `balance_after` is *derived* from the ledger
/// (receipts-first), never a point-in-time balance call.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LedgerEntry {
    pub timestamp: i64,
    pub slot: u64,
    pub signature: String,
    pub kind: EntryKind,
    /// Plain-English line item, e.g. "Swapped 1 SOL → 150 USDC on Jupiter".
    pub description: String,
    /// Net native SOL delta from the wallet's perspective (negative = out).
    pub amount_sol: f64,
    /// Per-token deltas; amounts in human units.
    pub amount_tokens: Vec<TokenDelta>,
    /// Network fee paid by the wallet, in SOL.
    pub fee_sol: f64,
    /// Running balance after this entry, in SOL. Derived from the ledger.
    pub balance_after_sol: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EntryKind {
    TransferIn,
    TransferOut,
    Swap,
    NftSale,
    NftPurchase,
    Fee,
    /// Honest fallback: we saw on-chain activity but can't classify it.
    /// Never a silent drop.
    Unclassified,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TokenDelta {
    pub mint: String,
    pub symbol: Option<String>,
    pub amount: f64,
}
