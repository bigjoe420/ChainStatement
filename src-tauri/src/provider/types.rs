use serde::{Deserialize, Serialize};

/// One normalized transfer of a token (or native SOL) within a tx.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenTransfer {
    pub mint: String,
    #[serde(default)]
    pub symbol: Option<String>,
    /// Human units (Helius applies token decimals).
    #[serde(rename = "tokenAmount", default)]
    pub amount: f64,
    #[serde(rename = "fromUserAccount", default)]
    pub from_user_account: Option<String>,
    #[serde(rename = "toUserAccount", default)]
    pub to_user_account: Option<String>,
}

/// One decoded transaction as returned by the Enhanced Transactions API.
/// NOTE: the API payload is camelCase — serde renames are load-bearing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecodedTransaction {
    pub signature: String,
    #[serde(default)]
    pub slot: u64,
    #[serde(default)]
    pub timestamp: i64,
    #[serde(rename = "type", default)]
    pub tx_type: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fee: u64,
    #[serde(rename = "nativeTransfers", default)]
    pub native_transfers: Vec<NativeTransfer>,
    #[serde(rename = "tokenTransfers", default)]
    pub token_transfers: Vec<TokenTransfer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeTransfer {
    #[serde(rename = "fromUserAccount", default)]
    pub from_user_account: Option<String>,
    #[serde(rename = "toUserAccount", default)]
    pub to_user_account: Option<String>,
    /// Lamports — divide by 1e9 for SOL.
    #[serde(default)]
    pub amount: f64,
}

/// getTransactionsForAddress item (history pagination page element).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddressTransactionItem {
    pub signature: String,
    #[serde(default)]
    pub slot: u64,
    #[serde(rename = "blockTime", default)]
    pub block_time: Option<i64>,
    pub err: Option<serde_json::Value>,
}

/// getTransactionsForAddress response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddressTransactionsPage {
    #[serde(default)]
    pub transactions: Vec<AddressTransactionItem>,
}

/// DAS getAsset response (subset — only what the ledger needs).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DasAsset {
    pub id: String,
    #[serde(default)]
    pub content: Option<serde_json::Value>,
    #[serde(default)]
    pub token_info: Option<DasTokenInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DasTokenInfo {
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub decimals: Option<u8>,
}

// --- Privacy Rings (SPR) shapes ------------------------------------------------
// All verified live 2026-11-29 (M4.4 probe) and re-verified 2026-11-30; raw
// captures live in `test-fixtures/spr/`. Collection keys differ per endpoint
// (`records` / `transactions`) — per-endpoint envelopes, no shared shape
// (F-01: never guess; these types are pinned to the captures).

/// getUserRecords record. `viewing_pubkey` is the 33-byte tagged X25519 key
/// (0x04 prefix) — the M4.5 Shielded Vault's local decryption key material.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SprUserRecord {
    pub owner: String,
    #[serde(rename = "nullifierPubkey")]
    pub nullifier_pubkey: String,
    #[serde(rename = "viewingPubkey")]
    pub viewing_pubkey: String,
    #[serde(rename = "mergeEncryption")]
    pub merge_encryption: u8,
}

/// getShieldedTransactionsBySignature page element: the event wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SprShieldedEntry {
    #[serde(default)]
    pub event_index: u64,
    pub transaction: SprShieldedTransaction,
}

/// The shielded half of a transaction. `tx_viewing_pk` is what an auditor
/// needs to verify the encrypted outputs — the M4.6 receipt attaches it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SprShieldedTransaction {
    pub slot: u64,
    #[serde(rename = "txSignature")]
    pub tx_signature: String,
    #[serde(rename = "eventIndex", default)]
    pub event_index: u64,
    #[serde(rename = "txViewingPk")]
    pub tx_viewing_pk: String,
    #[serde(default)]
    pub salt: String,
    #[serde(rename = "outputSlots", default)]
    pub output_slots: Vec<SprOutputSlot>,
    #[serde(default)]
    pub messages: Vec<serde_json::Value>,
    #[serde(default)]
    pub nullifiers: Vec<String>,
    #[serde(default)]
    pub proofless: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SprOutputSlot {
    #[serde(rename = "viewTag", default)]
    pub view_tag: String,
    #[serde(rename = "outputContext", default)]
    pub output_context: Option<SprOutputContext>,
    #[serde(default)]
    pub payload: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SprOutputContext {
    #[serde(default)]
    pub hash: String,
    #[serde(default)]
    pub tree: String,
    #[serde(rename = "treeId", default)]
    pub tree_id: u64,
    #[serde(rename = "leafIndex", default)]
    pub leaf_index: u64,
}
