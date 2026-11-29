use crate::provider::{DecodedTransaction, TokenTransfer};

use super::{EntryKind, LedgerEntry, TokenDelta};

/// Normalize a decoded transaction into ledger entries from the wallet's
/// perspective. Rules are deterministic and unit-tested against captured
/// fixture payloads (Phase 2); anything unrecognized lands in
/// `EntryKind::Unclassified`, never on the floor.
pub fn normalize_for_wallet(tx: &DecodedTransaction, wallet: &str) -> LedgerEntry {
    let wallet = wallet.trim();

    let mut sol_in = 0.0f64;
    let mut sol_out = 0.0f64;
    for nt in &tx.native_transfers {
        let amount = nt.amount;
        if nt.to_user_account.as_deref() == Some(wallet) {
            sol_in += amount;
        }
        if nt.from_user_account.as_deref() == Some(wallet) {
            sol_out += amount;
        }
    }

    let mut token_deltas: Vec<TokenDelta> = tx
        .token_transfers
        .iter()
        .filter_map(|tt| token_delta_for_wallet(tt, wallet))
        .collect();

    let kind = classify(tx, sol_in, sol_out, &token_deltas);

    // Fold the network fee into the SOL movement: a bank shows fees as debits.
    let fee_sol = tx.fee as f64 / 1e9;
    let amount_sol = sol_in - sol_out - fee_sol;

    // Enrich description with token symbols when the decode gave them.
    if token_deltas.iter().all(|d| d.symbol.is_none()) {
        token_deltas.clear(); // nothing wallet-relevant after all
    }

    LedgerEntry {
        timestamp: tx.timestamp,
        slot: tx.slot,
        signature: tx.signature.clone(),
        kind,
        description: if tx.description.is_empty() {
            "Unclassified on-chain activity".to_string()
        } else {
            tx.description.clone()
        },
        amount_sol,
        amount_tokens: token_deltas,
        fee_sol,
        balance_after_sol: 0.0, // filled by balance::derive_running_balances
    }
}

fn token_delta_for_wallet(tt: &TokenTransfer, wallet: &str) -> Option<TokenDelta> {
    let received = tt.to_user_account.as_deref() == Some(wallet);
    let sent = tt.from_user_account.as_deref() == Some(wallet);
    if !received && !sent {
        return None;
    }
    let sign = if received { 1.0 } else { -1.0 };
    Some(TokenDelta {
        mint: tt.mint.clone(),
        symbol: tt.symbol.clone(),
        amount: sign * tt.amount,
    })
}

fn classify(
    tx: &DecodedTransaction,
    sol_in: f64,
    sol_out: f64,
    tokens: &[TokenDelta],
) -> EntryKind {
    match tx.tx_type.as_str() {
        "SWAP" => EntryKind::Swap,
        "NFT_SALE" => EntryKind::NftSale,
        "NFT_PURCHASE" => EntryKind::NftPurchase,
        _ => {
            if sol_in > 0.0 && sol_out == 0.0 && tokens.iter().all(|d| d.amount > 0.0) {
                EntryKind::TransferIn
            } else if sol_out > 0.0 && sol_in == 0.0 && tokens.iter().all(|d| d.amount < 0.0) {
                EntryKind::TransferOut
            } else if tx.native_transfers.is_empty() && tx.token_transfers.is_empty() {
                // Both transfer lists empty: if the decoded type/description
                // still claims value movement (TRANSFER/SWAP/…), the decode
                // is incomplete — say so honestly instead of folding it
                // silently into "Fee" (observed live: TRANSFER rows from the
                // Enhanced API with empty native_transfers).
                let claims_movement = matches!(tx.tx_type.as_str(), "TRANSFER" | "SWAP");
                if claims_movement {
                    EntryKind::Unclassified
                } else {
                    EntryKind::Fee
                }
            } else {
                EntryKind::Unclassified
            }
        }
    }
}
