# Testing ChainStatement — the real-user flow

This is the repeatable checklist for testing ChainStatement the way a fresh
user would experience it — from a clean clone to a live shielded-decrypt
proof. It assumes Windows (the primary dev target); Git Bash is used for
shell commands.

**The one rule that governs everything else:** ChainStatement is read-only.
The app never asks for a private key, never signs, and the only secret it
ever accepts is the *decryption-only* viewing key — a key that cannot spend,
cannot derive nullifier secrets, lives only in memory, and is cleared on
restart. If any flow below seems to ask for more than that, that's a bug.

---

## 0. Prerequisites

- Git, Node.js (v24 tested), Rust toolchain (`rustup` stable)
- A free Helius API key — create one at [helius.dev](https://helius.dev).
  The app degrades gracefully without one (demo mode works), but every live
  step below needs it.

## 1. Fresh-clone setup (5 minutes)

This is also the exact path for the "wipe the machine and be a new user"
test.

```bash
git clone https://github.com/bigjoe420/ChainStatement.git
cd ChainStatement
npm install
cp .env.example .env          # then paste your HELIUS_API_KEY into .env
npm run tauri dev             # dev build, hot reload
# or: npm run tauri build     # installer you can hand to anyone
```

**Expect:** the app window opens, sidebar shows "Mainnet-beta" and
"Read-only · no keys, no signing."

## 2. Smoke test with zero network (1 minute)

Click **Devnet fixture**, then later **Mainnet sample** on the empty state.

**Expect:** a full statement renders instantly, with an amber **Demo** pill
and a provenance line ("zero network calls…"). The cluster pill says
"Devnet" / "Mainnet" per the fixture, not "Mainnet-beta" — the app is
showing you a snapshot, and it says so.

## 3. Live public statement (2 minutes)

Paste any mainnet address (your own wallet is the most convincing) and hit
Enter. Leave "full history" off first.

**Expect, in order:**

1. Balance lands within a second or two.
2. The ledger fills in after pagination + decode (tens of seconds for a
   busy wallet).
3. Rows carry plain-English descriptions, signed amounts, running balances.
4. Transfer rows show a **shielded ring** badge when the counterparty is
   registered with Privacy Rings, **public** when checked and not
   registered. (No badge = the registration lookup failed or was skipped —
   never a wrong guess.)
5. Month navigation works; the first period may say "open balance
   anchored to on-chain balance" (windowed fetches anchor so pre-window
   funds don't render as negatives).
6. **Export CSV / JSON / HTML** writes to `Documents/ChainStatement/` and
   shows the path.
7. **Receipt** on any row writes a printable HTML receipt plus a
   verifiable JSON bundle (signature + SHA-256) into
   `Documents/ChainStatement/receipts/`. For shielded transactions it
   attaches the ring evidence (txViewingPk) when the index serves it.

## 4. The Shielded Vault, end to end (the M4.5 feature)

This is the feature you came for: prove what a shielded transaction says,
using only a viewing key, with the app never signing anything.

### 4a. Manufacture a real shielded transaction (devnet)

The devnet harness lives outside the repo (local-only, holds disposable
devnet secrets). From the repo root:

```bash
cd devnet-harness
node setup-shielded.mjs
```

- First run: it prints `alice solana: <addr>` and exits asking you to fund
  alice. Send devnet SOL to that address (faucet.solana.com or
  `solana airdrop`), then run it again.
- It registers alice and bob with the Privacy Rings user registry, alice
  deposits 0.9 SOL shielded, then shield-transfers 0.4 SOL to bob.
- **Known external dependency:** the devnet Photon indexer lags chain head,
  sometimes by a million+ slots. The deposit must be *indexed* before the
  transfer leg can build. The script exits politely if sync finds nothing;
  re-run it later — it resumes from `state.json` and never repeats a
  completed step.
- On success it writes `material.json` with everything below.

### 4b. Point the app at devnet

Add to `.env`:

```
CHAIN_RPC_BASE=https://devnet.helius-rpc.com
```

Restart the app. **Expect:** the cluster pill reads **Devnet** everywhere
(mainnet remains the default when the line is absent).

### 4c. Import the viewing key

From `devnet-harness/material.json`, copy `bob.viewingSecretHex` (64 hex
chars). In the app sidebar, **Shielded Vault → Import viewing key…**, paste,
Import.

**Expect:**

- The panel shows "Key imported" with a fingerprint.
- Hover the fingerprint: the full viewing pubkey (base64) appears. Compare
  it against `material.json` → `bob.viewingPublicKeyHex` (convert hex →
  base64 — e.g. any hex/base64 converter; they must match). **This is the
  verification step that makes everything downstream trustworthy.**

### 4d. Open the transfer

Shielded transfers are invisible on the public ledger — that's the point —
so use the signature box in the Vault panel. Paste the transfer signature
(`material.json` → `transferTx`) and click **Decrypt**.

**Expect:**

- One or more proof cards: `slot N · confidential · names <owner> ·
  registration match ✓ · asset <id> · amount <n> · +34 bytes (blinding/
  program)` plus the full plaintext hex.
- **registration match ✓** is the load-bearing line: it means the slot's
  *on-chain registered* viewing pubkey equals your imported key's. AES-CTR
  output alone is unauthenticated; the registration match is what makes the
  plaintext a statement of fact. The amount for the fixture transfer is
  400000000 (0.4 SOL in lamports).
- Try alice's key on the same signature: you get *her* slots (sender
  bundle/change), not bob's. Try a random 64-hex key: clean error, nothing
  opens.

### 4e. Restart and confirm the vault is empty

Restart the app. **Expect:** the Vault panel shows "Import viewing key…" —
the key was never written to disk.

## 5. Headless verification (for developers)

The same production path runs without the UI:

```bash
cd src-tauri
DEVNET_TX_SIG=<transferTx> \
DEVNET_VIEWING_SECRET_HEX=<bob.viewingSecretHex> \
cargo test live_devnet_viewing_key_decrypt -- --ignored --nocapture
```

**Passes only if** the registration cross-check matches *and* the plaintext
header parses — the live proof that the decrypt engine and the index data
agree on a real transaction. Unit + fixture suites (no network, no key):

```bash
cargo test          # from src-tauri/
npm run build       # typecheck + bundle, from repo root
```

## 6. Honest limitations (known, by design)

- **Index retention:** `getShieldedTransactionsBySignature` returns empty
  for shielded entries that have aged out of the index. An empty result is
  never presented as proof a transaction was *not* shielded.
- **Index lag:** devnet Photon can trail chain head enormously; step 4a
  depends on it.
- **Registration is point-in-time:** a counterparty who unregisters loses
  the badge on the next fetch. Deliberately not cached.
- **Read-only means read-only:** no sending, no swapping, no keychain — by
  the product's founding decision, not oversight.

## 7. Quick regression map

| Area | Cover with |
|---|---|
| Demo bundles | §2 both fixtures |
| Statement pipeline | §3 + `cargo test` (13 fixture tests) |
| Windowed balances | §3 with a 90-day window on a funded wallet |
| Receipts | §3 step 7 (public + shielded rows) |
| Ring badges | §3 step 4 |
| Vault import/decrypt | §4c–4e |
| Vault session-only posture | §4e |
| Devnet config switch | §4b pill + §4 full flow |
