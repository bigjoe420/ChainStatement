pub mod helius;
pub mod types;

pub use helius::HeliusProvider;
pub use types::*;

/// Methods the provider is allowed to call. Read-only whitelist —
/// anything not listed here must never be reachable through the client.
///
/// The two SPR (Privacy Rings) entries are owner-approved additions
/// (2026-11-30) — same precedent as `getBalance`: read-only, no signing
/// surface, no generic passthrough. They route to the `/v1/spr/<method>`
/// path prefix (see `AppConfig::spr_url`), not the JSON-RPC root.
/// `getEncryptedUtxosByTags` is deliberately NOT whitelisted yet — it
/// arrives with M4.5 after the decryption-crate dependency security pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowedMethod {
    GetTransactionsForAddress,
    GetAsset,
    GetAssetBatch,
    GetTokenAccounts,
    GetBalance,
    GetSlot,
    GetUserRecords,
    GetShieldedTransactionsBySignature,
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
            Self::GetUserRecords => "getUserRecords",
            Self::GetShieldedTransactionsBySignature => "getShieldedTransactionsBySignature",
        }
    }

    /// SPR methods answer on the `/v1/spr/` path prefix instead of the
    /// JSON-RPC root (verified raw 2026-11-30).
    pub fn is_spr(&self) -> bool {
        matches!(
            self,
            Self::GetUserRecords | Self::GetShieldedTransactionsBySignature
        )
    }
}
