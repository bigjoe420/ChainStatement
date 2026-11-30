// ChainStatement devnet harness — creates real shielded activity on Solana
// devnet via the official @heliuslabs/zolana TS SDK, then dumps every secret
// and identifier ChainStatement's Rust decrypt module needs to verify against.
//
// Devnet only. All keys are disposable. Never run against mainnet material.
//
// Usage: node setup-shielded.mjs
// Reads HELIUS_API_KEY from ../.env.

import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { randomBytes } from "node:crypto";
import {
  createKeyPairSignerFromPrivateKeyBytes,
  getSignatureFromTransaction,
  sendAndConfirmTransactionFactory,
  signTransactionWithSigners,
} from "@solana/kit";
import {
  LocalKeys,
  ShieldedKeypair,
  SigningKey,
  SOL_MINT,
  Wallet,
  buildDepositTransaction,
  buildRegistrationTransaction,
  buildTransferTransaction,
  createZolanaClient,
  syncWallet,
} from "@heliuslabs/zolana";

const hex = (u8) => Buffer.from(u8).toString("hex");
const unhex = (s) => new Uint8Array(Buffer.from(s, "hex"));

function loadHeliusKey() {
  const env = readFileSync(new URL("../.env", import.meta.url), "utf8");
  const m = env.match(/^HELIUS_API_KEY=(.+)$/m);
  if (!m) throw new Error("HELIUS_API_KEY not found in ../.env");
  return m[1].trim();
}

const API_KEY = loadHeliusKey();
const INDEXER = "https://devnet.helius-rpc.com/v1/spr";
const PROVER = "https://devnet.helius-rpc.com/v1/spr";
const RPC = `https://devnet.helius-rpc.com/?api-key=${API_KEY}`;

const DEBUG_FETCH = process.env.DEBUG_FETCH === "1";
const wrappedFetch = DEBUG_FETCH
  ? async (url, init) => {
      const res = await globalThis.fetch(url, init);
      const clone = res.clone();
      clone.text().then((body) => {
        console.log(`[fetch] ${init?.method ?? "GET"} ${String(url).slice(0, 120)} -> ${res.status} ${body.slice(0, 300)}`);
      });
      return res;
    }
  : undefined;

const client = await createZolanaClient({
  solanaRpcUrl: RPC,
  indexerUrl: INDEXER,
  proverUrl: PROVER,
  apiKey: API_KEY,
  commitment: "confirmed",
  proofDataSource: "client",
  indexerConfig: {
    poll: { numRetries: 45, delayMs: 1_000n, maxDelayMs: 15_000n },
  },
  ...(wrappedFetch ? { fetch: wrappedFetch } : {}),
});

const sendAndConfirm = sendAndConfirmTransactionFactory({
  rpc: client.solanaRpc,
  rpcSubscriptions: client.solanaRpcSubscriptions,
});

async function submit(transaction, signers) {
  const list = Array.isArray(signers) ? signers : [signers];
  const signed = await signTransactionWithSigners(list, transaction);
  await sendAndConfirm(signed, { commitment: "confirmed" });
  return getSignatureFromTransaction(signed);
}

async function airdrop(address, lamports) {
  // Helius devnet faucet API (documented); falls back to requestAirdrop.
  const res = await fetch("https://devnet.helius-rpc.com/faucet?api-key=" + API_KEY, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ address, lamports: Number(lamports) }),
  });
  if (res.ok) return;
  const sig = await client.solanaRpc.requestAirdrop(address, lamports).send();
  console.log("faucet fallback, requestAirdrop:", sig);
}

// ---- two identities: alice (sender) and bob (recipient) ----
// Seeds persist in seeds.json so the wallets are stable across runs and we
// can fund alice's address before running the on-chain steps.
let aliceSeed, bobSeed;
const seedsPath = new URL("./seeds.json", import.meta.url);
if (existsSync(seedsPath)) {
  const saved = JSON.parse(readFileSync(seedsPath, "utf8"));
  aliceSeed = unhex(saved.aliceSeedHex);
  bobSeed = unhex(saved.bobSeedHex);
  console.log("loaded persisted seeds from seeds.json");
} else {
  aliceSeed = randomBytes(32);
  bobSeed = randomBytes(32);
  writeFileSync(seedsPath, JSON.stringify({ aliceSeedHex: hex(aliceSeed), bobSeedHex: hex(bobSeed) }));
  console.log("generated new seeds -> seeds.json");
}

const aliceSigner = await createKeyPairSignerFromPrivateKeyBytes(aliceSeed);
const bobSigner = await createKeyPairSignerFromPrivateKeyBytes(bobSeed);

const alice = ShieldedKeypair.fromKeypair(SigningKey.fromEd25519Bytes(aliceSeed.slice()));
const bob = ShieldedKeypair.fromKeypair(SigningKey.fromEd25519Bytes(bobSeed.slice()));

console.log("alice solana:", aliceSigner.address);
console.log("bob   solana:", bobSigner.address);
console.log("alice viewing_pk:", hex(alice.viewingPublicKey().toBytes()));
console.log("bob   viewing_pk:", hex(bob.viewingPublicKey().toBytes()));

// ---- fund alice if needed (bob never submits txs; alice pays his fees) ----
async function balanceOf(address) {
  const res = await fetch(RPC, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "getBalance", params: [address] }),
  });
  const json = await res.json();
  return BigInt(json.result?.value ?? 0);
}
const aliceLamports = await balanceOf(aliceSigner.address);
const earlyStatePath = new URL("./state.json", import.meta.url);
const earlyState = existsSync(earlyStatePath) ? JSON.parse(readFileSync(earlyStatePath, "utf8")) : {};
if (!earlyState.depositTx && aliceLamports < 905_000_000n) {
  console.log(`alice balance ${(Number(aliceLamports) / 1e9).toFixed(3)} SOL — too low to deposit 0.9; fund via faucet.solana.com`);
  process.exit(2);
}

// ---- register both in the user registry (alice pays bob's fee) ----
console.log("registering alice...");
const regAlice = await buildRegistrationTransaction({
  client,
  owner: aliceSigner.address,
  address: alice.shieldedAddress(),
  payer: aliceSigner.address,
});
console.log(regAlice === undefined ? "  alice already registered, skipping" : `  reg alice tx: ${await submit(regAlice, aliceSigner)}`);

console.log("registering bob...");
const regBob = await buildRegistrationTransaction({
  client,
  owner: bobSigner.address,
  address: bob.shieldedAddress(),
  payer: aliceSigner.address,
});
console.log(regBob === undefined ? "  bob already registered, skipping" : `  reg bob tx: ${await submit(regBob, [aliceSigner, bobSigner])}`);

// ---- state (idempotent re-runs; indexer lag can force retries) ----
const statePath = new URL("./state.json", import.meta.url);
const state = existsSync(statePath) ? JSON.parse(readFileSync(statePath, "utf8")) : {};

// ---- alice deposits into her shielded balance (skip if already done) ----
const aliceWallet = new Wallet({ identity: alice.shieldedAddress() });
const aliceKeys = LocalKeys.fromKeypair(alice, client.proofService);

console.log("syncing alice...");
await syncWallet({ client, wallet: aliceWallet, keys: aliceKeys });
const aliceBalance = () => {
  try { return aliceWallet.balance(SOL_MINT).amount; } catch { return 0n; }
};
console.log("  alice private balance:", aliceBalance().toString());

if (!state.depositTx && aliceBalance() === 0n) {
  console.log("depositing 0.9 SOL (alice)...");
  const deposit = await buildDepositTransaction({
    client,
    feePayer: aliceSigner.address,
    recipient: alice.shieldedAddress(),
    amount: 900_000_000n,
  });
  state.depositTx = await submit(deposit, aliceSigner);
  console.log("  deposit tx:", state.depositTx);
  const depositSlot = await client.confirmTransaction(state.depositTx);
  await syncWallet({ client, wallet: aliceWallet, keys: aliceKeys, config: { requireSlot: depositSlot } });
  console.log("  alice private balance:", aliceBalance().toString());
} else {
  console.log("  deposit already done:", state.depositTx ?? "(visible in sync)");
}

// ---- alice shield-transfers to bob (skip if already done) ----
const bobWallet = new Wallet({ identity: bob.shieldedAddress() });
const bobKeys = LocalKeys.fromKeypair(bob, client.proofService);

if (!state.transferTx) {
  console.log("transferring 0.4 SOL alice -> bob (shielded)...");
  const transfer = await buildTransferTransaction({
    client,
    feePayer: aliceSigner.address,
    wallet: aliceWallet,
    keys: aliceKeys,
    payments: [{ destination: { address: bobSigner.address }, amount: 400_000_000n, mint: SOL_MINT }],
  });
  state.transferTx = await submit(transfer, aliceSigner);
  console.log("  transfer tx:", state.transferTx);
  const transferSlot = await client.confirmTransaction(state.transferTx);

  await syncWallet({ client, wallet: aliceWallet, keys: aliceKeys, config: { requireSlot: transferSlot } });
  await syncWallet({ client, wallet: bobWallet, keys: bobKeys, config: { requireSlot: transferSlot } });
  console.log("  alice private balance after:", aliceBalance().toString());
  try { console.log("  bob   private balance after:", bobWallet.balance(SOL_MINT).amount.toString()); } catch { console.log("  bob   private balance after: 0"); }
} else {
  console.log("  transfer already done:", state.transferTx);
  await syncWallet({ client, wallet: bobWallet, keys: bobKeys });
  try { console.log("  bob   private balance:", bobWallet.balance(SOL_MINT).amount.toString()); } catch { console.log("  bob   private balance: 0"); }
}
writeFileSync(statePath, JSON.stringify(state, null, 2));

// ---- dump material for the Rust decrypt verification ----
// The viewing secrets below are what a REAL user would import into
// ChainStatement. Bob's is the recipient-side key (decrypts the recipient
// slot); alice's decrypts her sender change bundle.
const material = {
  cluster: "devnet",
  rpc: "https://devnet.helius-rpc.com/v1/spr",
  depositTx: state.depositTx,
  transferTx: state.transferTx,
  alice: {
    solana: aliceSigner.address,
    ownerSeedHex: hex(aliceSeed),
    viewingSecretHex: hex(alice.viewingKey().secretBytes()),
    viewingPublicKeyHex: hex(alice.viewingPublicKey().toBytes()),
  },
  bob: {
    solana: bobSigner.address,
    ownerSeedHex: hex(bobSeed),
    viewingSecretHex: hex(bob.viewingKey().secretBytes()),
    viewingPublicKeyHex: hex(bob.viewingPublicKey().toBytes()),
  },
};
writeFileSync(new URL("./material.json", import.meta.url), JSON.stringify(material, null, 2));
console.log("\nwrote material.json (devnet secrets — disposable, never commit)");
