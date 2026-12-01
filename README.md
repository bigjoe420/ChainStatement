# ChainStatement

**Any Solana wallet address in. A bank-grade statement out.**

![ChainStatement — monthly statement view](docs/screenshot-statement.png)

ChainStatement is a local-first, read-only desktop app (Tauri v2 — Rust
backend, React frontend) that turns any Solana wallet's on-chain history
into a proper bank statement: plain-English ledger entries, running
balances *derived from the ledger itself*, monthly statement periods with
open/close balances, and export to CSV / JSON / printable HTML. Every row
links its on-chain receipt — signature and slot — so any entry can be
independently re-verified against the chain.

> Wallets don't have bank statements. Block explorers show raw
> transactions one at a time — no running balance, no periods, no
> export, nothing you'd hand to an accountant. ChainStatement is the
> missing statement.

The same wallet, both views — a raw explorer dump versus a statement:

| Raw explorer (Solscan) | ChainStatement |
|---|---|
| ![Raw explorer view of the same wallet](docs/screenshot-explorer.png) | ![Statement view of the same wallet](docs/screenshot-statement.png) |

Explorer rows are one-at-a-time transaction records: signatures, relative
timestamps, no running balance, no periods. The statement derives open and
close balances from the ledger itself, groups rows into monthly periods,
and keeps every row receipt-linked — the explorer answers "what happened",
the statement answers "where did it leave me."

## Features

- **Derived balances, not snapshots.** Open balance, per-row running
  balances, and close balances are all computed from the decoded
  transfers in each transaction — the way a bank core computes a
  statement from its books. The only point-in-time read is the header's
  *current* balance (a partial window can't derive it), and the UI
  labels it as such.
- **Monthly statement periods** with period tabs, transaction counts,
  and open/close balances per period.
- **Receipts over vibes.** Every row carries its signature, slot, and
  the decoded fields it rests on. Activity the decoder can't classify
  renders as an honest *Unclassified* line — never silently dropped,
  never a black-box score.
- **One-click export** of any period to CSV, JSON, or a standalone
  printable HTML document, written to `Documents/ChainStatement/`.
- **Demo modes with zero setup.** Two embedded statement snapshots — a
  synthetic devnet fixture and a live-captured mainnet sample — render
  instantly, with no API key and no network calls. Demo data is always
  visibly labeled (badge, provenance line, snapshot date).

![Empty state — address in, or open a demo](docs/screenshot-empty-state.png)

## Why balances are derived from the ledger

A bank doesn't snapshot your balance; it computes your statement from its
books. ChainStatement does the same: the statement is a *computation over
receipts* (the decoded transfers in each transaction), never a series of
point-in-time balance calls. That makes the statement receipts-first and
re-verifiable end to end — given the rows, anyone can replay the running
balances.

One honest consequence: on a **windowed fetch** (e.g. last 90 days), the
true balance before the window is unobserved, so the first period's
running balances start from zero and can read negative until the ledger
catches up. Full history is available as an explicit opt-in, and the
statement schema carries an `open_balance_partial` flag for surfacing the
caveat.

## Architecture (short version)

- **Rust backend owns all chain I/O** via Helius — Enhanced Transactions
  (batch decode), `getTransactionsForAddress` (paginated history), DAS
  (token metadata). The `provider` module is the only RPC boundary; the
  frontend never talks to an endpoint directly.
- **Strictly non-custodial, read-only.** The input surface is exactly one
  public wallet address (plus optional period filters). Whitelisted
  read-only methods only — no `sendTransaction`, no signing paths, no
  generic JSON-RPC passthrough. No key material exists anywhere in the
  app.
- **Metered-endpoint discipline.** Decode is billed per transaction, so
  decoded transactions and token metadata are cached on disk keyed by
  signature/mint (chain data is immutable — a cache entry never goes
  stale). The default fetch window is the last 90 days; full history is
  an explicit opt-in.
- **Honest rows.** Unknown on-chain activity renders as an
  "unclassified" line — never silently dropped.
- **Deterministic demos.** Demo snapshots are generated artifacts
  committed to the repo (`src-tauri/demo-fixtures/`, regenerated via
  `cargo test --test demo_fixtures -- --include-ignored`) and embedded
  in the binary — a demo never touches the network.

More detail in [`docs/architecture.md`](docs/architecture.md) and
[`docs/helius.md`](docs/helius.md).

## Quickstart

```bash
cp .env.example .env       # 1. add your Helius API key to .env
npm install                # 2. install frontend deps
npm run tauri dev          # 3. run the desktop app
```

Get a free Helius API key at [helius.dev](https://www.helius.dev) — or
skip the key entirely and click either demo button on the first screen.

## Build & diagnostics

```bash
npm run build              # frontend type-check + bundle
cargo check                # backend diagnostics (run inside src-tauri/)
cargo test                 # unit + fixture-driven integration tests
                           # (live mainnet tests are #[ignore] — see below)
```

Live integration tests hit the real API and are opt-in:

```bash
cargo test -- --include-ignored   # needs HELIUS_API_KEY in .env
```

## Repo layout

```
src-tauri/src/
  provider/    the ONLY Helius boundary (history, decode, DAS, cache)
  ledger/      normalization + derived running balances
  statement/   monthly periods + csv/json/html export
  demo.rs      embedded demo snapshots (load_demo)
  commands/    Tauri IPC endpoints (read-oriented)
src-tauri/demo-fixtures/   generated demo bundles (see NOTICE.md there)
test-fixtures/             captured live API payloads + the normalization
                           shape corpus that drives the ledger test suite
docs/                      curated docs + screenshots
```

## Status & roadmap

Working build: statement generation, bank-portal UI, export, demo modes,
and a fixture-driven ledger test suite are done and verified against
mainnet. Planned next: statement diff between periods, watchlist
re-checks, webhook-driven activity alerts, and a Privacy Rings "bank
portal" view (per-transaction proof-of-payment receipts).

Early software — verify important rows against the chain before relying
on them.
