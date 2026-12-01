# Architecture

## Layers

```
React + TS (bank-core UI)
    │  Tauri IPC (invoke commands, read-oriented only)
    ▼
commands/   ── IPC endpoints; inputs: address + period filters
    │
statement/  ── monthly periods, open/close balances, CSV/JSON/HTML export
    │
ledger/     ── deterministic normalization → LedgerEntry; running
    │            balances derived from the ledger (never point-in-time)
    │
provider/   ── THE ONLY Helius boundary:
               • getTransactionsForAddress (paginated history)
               • Enhanced Transactions (batch decode → plain English)
               • DAS getAsset / getAssetBatch (symbol, decimals)
    ▼
Helius (mainnet / devnet): read-only whitelist, no passthrough
```

## Invariants

1. The frontend never performs chain I/O; the Rust backend owns it all.
2. `provider` is the only RPC boundary. Transports swap without caller
   changes.
3. Read-only whitelist only: `getTransactionsForAddress`, `getAsset`,
   `getAssetBatch`, `getTokenAccounts`, `getSlot`, `getBalance`, the
   Enhanced Transactions decode endpoint, and two Privacy Rings reads,
   `getUserRecords` and `getShieldedTransactionsBySignature`. There is
   deliberately no generic JSON-RPC passthrough method in the client.
4. Balances are derived from the ledger: `balance_after` accumulates
   per-entry deltas, and period open/close come from the first and last
   entry of the period. When the ledger starts inside a period, the UI
   shows the open balance as *partial* rather than pretending.
5. Secrets and endpoints come from `.env` / config, never source.

## Balance derivation

```
entries (sorted by timestamp, slot) → running += amount_sol → balance_after
period.open  = first.balance_after − first.amount_sol
period.close = last.balance_after
```

Token balances are tracked per-mint via `amount_tokens`. SOL fees are
folded into `amount_sol` as debits, the way a bank shows fees.

## Export formats

- **CSV**: one flat row per entry, ready to paste into a spreadsheet.
- **JSON**: the full schema'd statement object, every receipt field kept.
- **HTML**: a printable statement, paper-white with monospace ledger
  columns.
