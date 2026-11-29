use serde::{Deserialize, Serialize};

/// One normalized transfer of a token (or native SOL) within a tx.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenTransfer {
    pub mint: String,
    pub symbol: Option<String>,
    pub amount: f64,
    pub from_user_account: Option<String>,
    pub to_user_account: Option<String>,
}

/// One decoded transaction as returned by the Enhanced Transactions API.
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
    #[serde(default)]
    pub native_transfers: Vec<NativeTransfer>,
    #[serde(default)]
    pub token_transfers: Vec<TokenTransfer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeTransfer {
    #[serde(default)]
    pub from_user_account: Option<String>,
    #[serde(default)]
    pub to_user_account: Option<String>,
    #[serde(default)]
    pub amount: f64,
}

/// getTransactionsForAddress item (history pagination page element).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddressTransactionItem {
    pub signature: String,
    #[serde(default)]
    pub slot: u64,
    #[serde(default)]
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
