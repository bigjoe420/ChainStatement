pub mod helius;
pub mod types;

pub use helius::HeliusProvider;
pub use types::*;

/// Methods the provider is allowed to call. Read-only whitelist —
/// anything not listed here must never be reachable through the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowedMethod {
    GetTransactionsForAddress,
    GetAsset,
    GetAssetBatch,
    GetTokenAccounts,
    GetBalance,
    GetSlot,
}

impl AllowedMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::GetTransactionsForAddress => "getTransactionsForAddress",
            Self::GetAsset => "getAsset",
            Self::GetAssetBatch => "getAssetBatch",
            Self::GetTokenAccounts => "getTokenAccounts",
            Self::GetBalance => "getBalance",
            Self::GetSlot => "getSlot",
        }
    }
}
