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
        let amount = nt.amount / 1e9; // lamports → SOL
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
            // Pure token movement (no native SOL change): in or out by the
            // sign of every wallet-relevant token delta.
            if sol_in == 0.0 && sol_out == 0.0 && !tokens.is_empty() {
                if tokens.iter().all(|d| d.amount > 0.0) {
                    EntryKind::TransferIn
                } else if tokens.iter().all(|d| d.amount < 0.0) {
                    EntryKind::TransferOut
                } else {
                    EntryKind::Unclassified
                }
            } else if sol_in > 0.0 && sol_out == 0.0 && tokens.iter().all(|d| d.amount > 0.0) {
                EntryKind::TransferIn
            } else if sol_out > 0.0 && sol_in == 0.0 && tokens.iter().all(|d| d.amount < 0.0) {
                EntryKind::TransferOut
            } else if sol_in == 0.0 && sol_out == 0.0 && tokens.is_empty() {
                // No wallet movement visible. Three honest cases:
                // (a) the decode shows NO transfers at all — if the decoded
                //     type still claims value movement (TRANSFER/SWAP), the
                //     decode is incomplete: say so instead of folding it
                //     silently into "Fee" (observed live, FRICTION_LOG F-01);
                // (b) the decode shows transfers between OTHER accounts and
                //     the wallet only paid the fee (fee payer / signer) — the
                //     fee is the one provable wallet impact → Fee;
                // (c) nothing there and no fee → Fee (a signer always pays
                //     the fee, so this is case (b) with empty lists).
                let claims_movement = matches!(tx.tx_type.as_str(), "TRANSFER" | "SWAP");
                let decode_empty =
                    tx.native_transfers.is_empty() && tx.token_transfers.is_empty();
                if decode_empty && claims_movement {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::DecodedTransaction;

    const WALLET: &str = "9HCTuTPEiQvkUtLmTZvK6uch4E3pDynwJTbNw6jLhp9z";

    /// Regression: the Enhanced Transactions API payload is camelCase.
    /// This raw JSON shape is copied from a live response — if renames
    /// break, native_transfers / token_transfers come back empty.
    #[test]
    fn parses_live_camelcase_payload_into_wallet_movement() {
        let raw = r#"{
            "signature": "sig1", "slot": 474100186, "timestamp": 1795685785,
            "type": "TRANSFER", "source": "SOLANA_PROGRAM_LIBRARY",
            "description": "x transferred 1 ABC to y", "fee": 5000,
            "nativeTransfers": [
                {"fromUserAccount": "someone", "toUserAccount": "9HCTuTPEiQvkUtLmTZvK6uch4E3pDynwJTbNw6jLhp9z", "amount": 1513840}
            ],
            "tokenTransfers": [
                {"mint": "Mint111", "tokenAmount": 2.5,
                 "fromUserAccount": "other", "toUserAccount": "9HCTuTPEiQvkUtLmTZvK6uch4E3pDynwJTbNw6jLhp9z"}
            ]
        }"#;
        let tx: DecodedTransaction = serde_json::from_str(raw).unwrap();
        assert_eq!(tx.native_transfers.len(), 1, "camelCase nativeTransfers must parse");
        assert_eq!(tx.token_transfers.len(), 1, "camelCase tokenTransfers must parse");

        let e = normalize_for_wallet(&tx, WALLET);
        // 1,513,840 lamports = 0.00151384 SOL in, minus 5000 lamports fee.
        assert!((e.amount_sol - (0.00151384 - 0.000005)).abs() < 1e-12);
        assert_eq!(e.amount_tokens.len(), 1);
        assert_eq!(e.amount_tokens[0].amount, 2.5);
        assert_eq!(e.kind, EntryKind::TransferIn);
    }
}
