# Helius Integration Notes

All chain access goes through `src-tauri/src/provider/`. Secrets come
from `HELIUS_API_KEY` in `.env` (gitignored). The base URL switches
between mainnet and devnet from config; nothing endpoint-shaped is
hard-coded outside `provider`.

## Endpoints

| Purpose | Endpoint | Transport |
|---|---|---|
| Paginated address history | `https://mainnet.helius-rpc.com/?api-key=…` → `getTransactionsForAddress` | JSON-RPC POST |
| Batch decode signatures into plain English | `https://api.helius.xyz/v0/transactions?api-key=…` (POST body: `{ "transactions": [sig…] }`, at most 100 per call) | REST POST |
| Token metadata (symbol, decimals) | same RPC URL → DAS `getAsset` / `getAssetBatch` | JSON-RPC POST |
| Privacy Rings reads (shielded accounts) | `<rpc_base>v1/spr/getUserRecords`, `<rpc_base>v1/spr/getShieldedTransactionsBySignature` | JSON-RPC POST |

The SPR paths have one quirk worth knowing: the URL path segment and the
JSON-RPC body `method` must match exactly, or the server answers with
-32601. The response envelope's `context.slot` is the chain head, not the
indexer's served tail, so it cannot be used as a freshness check.

## Call discipline

- Pagination tokens are honored until exhausted; a bounded page cap
  guarantees termination.
- Retries use exponential backoff with jitter. Helius is metered, so the
  client does not hammer.
- RPC error payloads are surfaced verbatim. They usually name the exact
  fix.
- Mainnet integration tests are `#[ignore]` by default, as a matter of
  public-RPC etiquette.

## Read-only whitelist

`getTransactionsForAddress`, `getAsset`, `getAssetBatch`,
`getTokenAccounts`, `getSlot`, `getBalance`, the Enhanced Transactions
decode endpoint, and the two SPR reads listed above. No
`sendTransaction`, no signing, no generic JSON-RPC passthrough.
