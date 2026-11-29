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
