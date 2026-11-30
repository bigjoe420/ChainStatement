// Verifies the @heliuslabs/zolana TS SDK's viewing-key derivation against the
// TSPP spec computed independently with @noble primitives, and prints the
// material the Rust decrypt module will be checked against.
//
// Ground truth: spec constants from helius-labs/privacy-rings derivation.rs
//   derivation_seed = ed25519_sign(seed, ed25519DerivationMessage(pubkey))  (RFC 8032)
//   prk   = HKDF-Extract(salt=∅, IKM=derivation_seed)
//   view  = clamp(HKDF-Expand(prk, "TSPP/view_key/ed25519/x25519/v1", 32))

import { readFileSync } from "node:fs";
import { ed25519 } from "@noble/curves/ed25519.js";
import { x25519 } from "@noble/curves/ed25519.js"; // re-exported curve25519 in v2
import { sha256 } from "@noble/hashes/sha2.js";
import { hkdf } from "@noble/hashes/hkdf.js";
import { SigningKey, ShieldedKeypair, ViewingKey } from "@heliuslabs/zolana";

const hex = (u8) => Buffer.from(u8).toString("hex");

// spec constants (verified against privacy-rings sdk-libs/keypair/src/derivation.rs)
const OFFCHAIN_MAGIC = new Uint8Array([0xff, ...new TextEncoder().encode("solana offchain")]);
const APP_DOMAIN = new Uint8Array([
  0x1d, 0x32, 0xa8, 0x85, 0x33, 0xaf, 0x12, 0xd3, 0x5e, 0x5a, 0xc6, 0xfc, 0xe8, 0x17, 0xa4, 0xcb,
  0x81, 0x0b, 0xcc, 0x41, 0x15, 0x38, 0x6b, 0x14, 0xa7, 0x8e, 0x8b, 0x2e, 0xf0, 0x9d, 0x86, 0x4c,
]);
const PAYLOAD = new TextEncoder().encode("TSPP/derive/v1");
const VIEW_INFO = new TextEncoder().encode("TSPP/view_key/ed25519/x25519/v1");

function ed25519DerivationMessage(pubkey) {
  const msg = new Uint8Array(85 + PAYLOAD.length);
  let o = 0;
  msg.set(OFFCHAIN_MAGIC, o); o += OFFCHAIN_MAGIC.length;
  msg[o++] = 0; // version
  msg.set(APP_DOMAIN, o); o += 32;
  msg[o++] = 0; // format
  msg[o++] = 1; // signer_count
  msg.set(pubkey, o); o += 32;
  msg[o++]= PAYLOAD.length & 0xff; msg[o++] = (PAYLOAD.length >> 8) & 0xff; // u16 LE
  msg.set(PAYLOAD, o);
  return msg;
}

function clamp(b) {
  b[0] &= 248; b[31] = (b[31] & 127) | 64;
  return b;
}

function deriveViewingSpec(seed) {
  const pub = ed25519.getPublicKey(seed);
  const msg = ed25519DerivationMessage(pub);
  const seedSig = ed25519.sign(msg, seed); // 64-byte signature = derivation_seed
  const prk = hkdf(sha256, seedSig, undefined, undefined, 32); // Extract(salt=∅) = HMAC(key=0x00*32? )
  // noble hkdf with no salt/info: extract uses empty salt (HashLen zeros per RFC 5869)
  const view = clamp(hkdf(sha256, seedSig, new Uint8Array(0), VIEW_INFO, 32));
  return { pub, view };
}

const seeds = JSON.parse(readFileSync(new URL("./seeds.json", import.meta.url), "utf8"));

for (const who of ["alice", "bob"]) {
  const seed = new Uint8Array(Buffer.from(seeds[`${who}SeedHex`], "hex"));
  const spec = deriveViewingSpec(seed);

  const signing = SigningKey.fromEd25519Bytes(seed.slice());
  const kp = ShieldedKeypair.fromKeypair(signing);
  const sdkSecret = kp.viewingKey().secretBytes();
  const sdkPub = kp.viewingPublicKey().toBytes();

  const sdkFromSpec = ViewingKey.fromDerivationSeed(ed25519.sign(ed25519DerivationMessage(spec.pub), seed));

  console.log(`${who}:`);
  console.log(`  spec  viewing secret: ${hex(spec.view)}`);
  console.log(`  sdk   viewing secret: ${hex(sdkSecret)}`);
  console.log(`  sdk(fromDerivationSeed): ${hex(sdkFromSpec.secretBytes())}`);
  console.log(`  spec==sdk secret: ${hex(spec.view) === hex(sdkSecret)}`);
  console.log(`  sdk viewing_pk: ${hex(sdkPub)}`);
  // independent x25519 pubkey check of the secret
  const xpub = x25519.getPublicKey(clamp(sdkSecret.slice()));
  const tagged = new Uint8Array(33); tagged[0] = 0x04; tagged.set(xpub, 1);
  console.log(`  noble-x25519 pk matches sdk pk: ${hex(tagged) === hex(sdkPub)}`);
}
