# Helius Integration Notes

All chain access goes through `src-tauri/src/provider/`. Secrets come
from `HELIUS_API_KEY` in `.env` (gitignored).

## Endpoints

| Purpose | Endpoint | Transport |
|---|---|---|
| Paginated address history | `https://mainnet.helius-rpc.com/?api-key=…` → `getTransactionsForAddress` | JSON-RPC POST |
| Batch decode signatures → plain English | `https://api.helius.xyz/v0/transactions?api-key=…` (POST body: `{ "transactions": [sig…] }`, ≤100 per call) | REST POST |
| Token metadata (symbol, decimals) | same RPC URL → DAS `getAsset` / `getAssetBatch` | JSON-RPC POST |

## Call discipline

- Pagination tokens honored until exhausted; bounded page cap guarantees
  termination.
- Retries: exponential backoff with jitter (Helius is metered — don't
  hammer).
- RPC error payloads are surfaced verbatim — they usually name the exact
  fix.
- Mainnet integration tests are `#[ignore]` by default (public-RPC
  etiquette).

## Read-only whitelist

`getTransactionsForAddress`, `getAsset`, `getAssetBatch`,
`getTokenAccounts`, `getSlot`, Enhanced Transactions decode. No
`sendTransaction`, no signing, no generic JSON-RPC passthrough.
