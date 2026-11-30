# ChainStatement devnet harness

Local-only test harness that creates **real shielded activity on Solana devnet**
via the official `@heliuslabs/zolana` TS SDK, and dumps every secret and
identifier ChainStatement's Rust decrypt module needs to verify against.

**Devnet only. All keys are disposable. Never run against mainnet material.**
Never commit secrets — `seeds.json`, `material.json`, `state.json`, keypair
files, and probe dumps are gitignored (see `.gitignore`; also excluded via
`.git/info/exclude`).

## What's here (committed)

- `setup-shielded.mjs` — the idempotent end-to-end flow: creates alice/bob
  wallets (seeds persisted locally in `seeds.json`), registers both with the
  devnet user-registry (bob's registration requires his own signature — payer
  alone is insufficient), deposits shielded SOL, builds + fires the
  alice→bob shielded transfer, writes `material.json` (bob's viewing secret,
  tx ids). Re-runs resume from `state.json` and skip completed steps.
- `sdk-encrypt.mjs` — cross-implementation fixture generator: runs the SDK's
  production encrypt path and writes `test-fixtures/spr/sdk_composition.json`
  for the Rust decrypt known-answer test (committed fixture; random keys).
- `verify-keys.mjs` — 3-way viewing-key derivation check (spec noble vs SDK
  vs SDK fromDerivationSeed; x25519 pubkeys must match).
- `package.json` / `package-lock.json` — pinned `@heliuslabs/zolana`
  0.5.0-alpha (runs natively on Windows/node24; no WSL/Docker).

## Setup

```sh
npm install        # in this directory
# HELIUS_API_KEY=<key> in ../.env (repo root; never commit .env)
node setup-shielded.mjs
```

## Operational notes

- SPR/indexer endpoints: `https://devnet.helius-rpc.com/v1/spr` (Photon-compatible;
  older envelope `data` + `paginationToken`, see FRICTION_LOG F-07).
- The devnet Photon indexer can lag chain head by millions of slots and even
  diverge — if `state.json` shows `depositTx` but the SDK finds no UTXOs,
  check the indexer before debugging the harness (F-07 in FRICTION_LOG).
- Consumes devnet SOL: fund alice via faucet.solana.com (public airdrops and
  the Helius faucet are unreliable; see PROGRESS session 7).
