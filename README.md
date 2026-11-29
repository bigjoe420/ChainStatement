# ChainStatement

**Any Solana wallet address in. A bank-grade statement out.**

ChainStatement is a local-first, read-only desktop utility (Tauri v2 —
Rust backend, React frontend) that turns any Solana wallet's on-chain
history into a proper bank statement: plain-English ledger entries,
running balances *derived from the ledger itself*, monthly statement
periods with open/close balances, and export to CSV / JSON / printable
HTML. Every row links its on-chain receipt — signature and slot — so any
entry can be independently re-verified.

> Wallets don't have bank statements. Block explorers show raw
> transactions one at a time — no running balance, no periods, no
> export, nothing you'd hand to an accountant. ChainStatement is the
> missing statement.

## Why balances are derived from the ledger

A bank doesn't snapshot your balance; it computes your statement from
its books. ChainStatement does the same: open balance, running balances,
and close balances are all *computations over receipts* (the decoded
transfers in each transaction), never point-in-time balance calls. That
makes the statement receipts-first and re-verifiable end to end.

## Architecture (short version)

- **Rust backend owns all chain I/O** via Helius — Enhanced Transactions
  (batch decode), `getTransactionsForAddress` (paginated history), DAS
  (token metadata). The `provider` module is the only RPC boundary; the
  frontend never talks to an endpoint directly.
- **Strictly non-custodial, read-only.** Input surface is exactly one
  public wallet address (plus optional period filters). Whitelisted
  read-only methods only — no `sendTransaction`, no signing paths, no
  generic JSON-RPC passthrough.
- **Honest rows.** Unknown on-chain activity renders as an
  "unclassified" line — never silently dropped.

## Quickstart

```bash
cp .env.example .env       # 1. add your Helius API key to .env
npm install                # 2. install frontend deps
npm run tauri dev          # 3. run the desktop app
```

Get a free Helius API key at [helius.dev](https://www.helius.dev).

## Build & diagnostics

```bash
npm run build              # frontend type-check + bundle
cargo check                # backend diagnostics (run inside src-tauri/)
cargo test                 # unit tests (mainnet integration tests are #[ignore])
```

## Docs & DevRel

- `docs/` — curated technical docs.
- `FRICTION_LOG.md` — developer-experience log kept from day one (a
  first-class deliverable of this project).
- `devrel/` — public DevRel synthesis: DX report, demo walkthrough.

## Status

Early build. See `ROADMAP.md` (local checkout) for milestone progress.
