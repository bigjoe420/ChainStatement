//! M4.5 Shielded Vault — local-only Privacy Rings decryption (phase 1:
//! transfer-output decryption, no Poseidon integrity recompute yet).
//!
//! Implements the public TSPP spec (helius-labs/privacy-rings
//! `docs/spec.md`, "AES Key derivation" + "Transaction Viewing Key"):
//!
//! ```text
//! view_root         = HKDF-Extract(salt="TSPP/view_root/x25519/v1", IKM=viewing_sk)
//! tx_viewing_secret = HKDF-Expand(view_root, "TSPP/tx_viewing/x25519/v1", L=32)
//! tx_viewing_sk     = clamp(HKDF(salt=first_nullifier, IKM=tx_viewing_secret,
//!                              info="TSPP/tx_viewing/x25519/v1", L=32))
//! tx_viewing_pk     = 0x04 || X25519(tx_viewing_sk, 9)
//!
//! // per ciphertext slot i (see spec: ordinals, messages continue the count):
//! ikm   = ECDH(tx_viewing_sk, recipient_viewing_pk)
//!         || tx_viewing_pk || recipient_viewing_pk          // 32 + 33 + 33 B
//! okm   = HKDF-SHA256(salt=∅, IKM=ikm,
//!                     info="TSPP/hpke/" || "TSPP/tx" || salt || u32_be(i), L=44)
//! key   = okm[0..32];  nonce = okm[32..44]                    // 12 B
//! plain = AES-256-CTR(key, nonce, ciphertext)                 // first block nonce||u32_be(2)
//! ```
//!
//! The owner-side sync path uses DH symmetry: `ECDH(owner_sk, tx_viewing_pk)`
//! equals `ECDH(tx_viewing_sk, owner_viewing_pk)`, so the published
//! `txViewingPk` from `getShieldedTransactionsBySignature` plus the owner's
//! viewing key decrypts every output slot of the transaction.
//!
//! SECURITY RULES (KIMI.md §2, M4.5): viewing-key material lives only in
//! this module's zeroizing types, is never logged, never serialized to IPC
//! payloads in the clear, and the crate adds no network I/O and no
//! signing/keypair code (dependency security pass, 2026-11-30).

use aes::Aes256;
use ctr::cipher::{KeyIvInit, StreamCipher};
use ctr::Ctr32BE;
use hkdf::Hkdf;
use sha2::Sha256;
use thiserror::Error;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// Domain labels from the spec — load-bearing, every byte matters.
const VIEW_ROOT_SALT: &[u8] = b"TSPP/view_root/x25519/v1";
const TX_VIEWING_INFO: &[u8] = b"TSPP/tx_viewing/x25519/v1";
const HPKE_PREFIX: &[u8] = b"TSPP/hpke/";
const TX_LABEL: &[u8] = b"TSPP/tx";

#[derive(Debug, Error)]
pub enum ShieldedError {
    #[error("viewing key must be exactly 32 bytes, got {0}")]
    BadSecretLength(usize),
    #[error("X25519 public key must be 33 bytes (0x04 || u), got {0}")]
    BadPublicLength(usize),
    #[error("public key tag must be 0x04, got {0:#04x}")]
    BadPublicTag(u8),
    #[error("low-order X25519 peer rejected (all-zero ECDH)")]
    LowOrderPeer,
    #[error("salt must be 16 bytes, got {0}")]
    BadSaltLength(usize),
    #[error("base64 decode failed: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("HKDF expand failed: length exceeds hash output limit")]
    Hkdf,
}

/// A Privacy Rings viewing key: the clamped X25519 secret half. Zeroizing —
/// dropped copies scrub their bytes. NEVER log, NEVER put in an IPC payload.
#[derive(Clone)]
pub struct ViewingKey {
    secret: Zeroizing<StaticSecret>,
}

impl ViewingKey {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ShieldedError> {
        if bytes.len() != 32 {
            return Err(ShieldedError::BadSecretLength(bytes.len()));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(bytes);
        // Canonical form per the TSPP reference: clamp before storing so the
        // view-root HKDF uses the canonicalized secret as IKM. X25519 would
        // clamp at every multiply anyway, but the HKDF IKM is the pre-multiply
        // byte string, so the clamp must be explicit here.
        arr[0] &= 248;
        arr[31] = (arr[31] & 127) | 64;
        Ok(Self {
            secret: Zeroizing::new(StaticSecret::from(arr)),
        })
    }

    /// `0x04 || X25519(secret, 9)` — the on-chain/registry viewing pubkey.
    pub fn public_key_bytes(&self) -> [u8; 33] {
        tagged_public(&self.secret)
    }

    /// Derive the single-use transaction viewing key for one transaction
    /// (`first_nullifier` = the published nullifier of input slot 0).
    pub fn transaction_viewing_key(
        &self,
        first_nullifier: &[u8; 32],
    ) -> Result<TransactionViewingKey, ShieldedError> {
        // tx_viewing_secret from the view root (spec: ViewingKey/Derived secrets).
        let view_root = Hkdf::<Sha256>::new(Some(VIEW_ROOT_SALT), self.secret.as_bytes());
        let mut tx_viewing_secret = Zeroizing::new([0u8; 32]);
        view_root
            .expand(TX_VIEWING_INFO, tx_viewing_secret.as_mut())
            .map_err(|_| ShieldedError::Hkdf)?;

        // tx_viewing_sk = clamp(HKDF(salt=first_nullifier, IKM=tx_viewing_secret, ...)).
        // The official vectors name this clamped result `tx_viewing_secret` and
        // publish it; the reference `from_bytes` clamps again at storage time,
        // but clamping here too keeps the stored bytes canonical in every
        // snapshot of the derivation.
        let hk = Hkdf::<Sha256>::new(Some(first_nullifier), tx_viewing_secret.as_ref());
        let mut sk = Zeroizing::new([0u8; 32]);
        hk.expand(TX_VIEWING_INFO, sk.as_mut()).map_err(|_| ShieldedError::Hkdf)?;
        sk[0] &= 248;
        sk[31] = (sk[31] & 127) | 64;

        let secret = Zeroizing::new(StaticSecret::from(*sk));
        let public = tagged_public(&secret);
        Ok(TransactionViewingKey { secret, public })
    }

    /// Owner-side sync decrypt (DH symmetry — see module docs): decrypt one
    /// ciphertext slot of a transaction whose `txViewingPk` is published.
    /// `salt_b64` is the API's base64 salt; `slot` is the ciphertext
    /// ordinal (0 = sender bundle, 1+j = recipient j, messages continue).
    pub fn decrypt_slot(
        &self,
        tx_viewing_pk: &[u8; 33],
        salt_b64: &str,
        slot: u32,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, ShieldedError> {
        let salt = Zeroizing::new(base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            salt_b64,
        )?);
        let salt: &[u8; 16] = salt
            .as_slice()
            .try_into()
            .map_err(|_| ShieldedError::BadSaltLength(salt.len()))?;
        // holder = owner (the recipient); peer = the published tx key.
        decrypt_slot_ordered(
            &self.secret,
            &self.public_key_bytes(),
            tx_viewing_pk,
            salt,
            slot,
            ciphertext,
            false,
        )
    }
}

/// The single-use per-transaction viewing keypair.
#[derive(Clone)]
pub struct TransactionViewingKey {
    secret: Zeroizing<StaticSecret>,
    /// `0x04 || u`, published in the transaction (the receipt's txViewingPk).
    public: [u8; 33],
}

impl TransactionViewingKey {
    pub fn public_key_bytes(&self) -> [u8; 33] {
        self.public
    }

    /// Sender-side decrypt (and the shape the known-answer vectors test):
    /// decrypt slot `slot` addressed to `recipient_viewing_pk`.
    pub fn decrypt_for(
        &self,
        recipient_viewing_pk: &[u8; 33],
        salt: &[u8; 16],
        slot: u32,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, ShieldedError> {
        decrypt_slot_ordered(
            &self.secret,
            &self.public,
            recipient_viewing_pk,
            salt,
            slot,
            ciphertext,
            true,
        )
    }
}

/// The spec's AES Key derivation + AES-256-CTR, shared by both sides.
/// `holder`/`holder_public` is whichever keypair we hold; `peer_public`
/// the other side's tagged pubkey; `holder_is_tx` disambiguates the
/// ikm ordering (spec: ikm is ALWAYS tx_viewing_pk || recipient_pk).
fn decrypt_slot_ordered(
    holder: &StaticSecret,
    holder_public: &[u8; 33],
    peer_public: &[u8; 33],
    salt: &[u8; 16],
    slot: u32,
    ciphertext: &[u8],
    holder_is_tx: bool,
) -> Result<Vec<u8>, ShieldedError> {
    let peer_u = PublicKey::from(
        <[u8; 32]>::try_from(&peer_public[1..33])
            .map_err(|_| ShieldedError::BadPublicLength(peer_public.len()))?,
    );
    let shared = holder.diffie_hellman(&peer_u);
    if !shared.was_contributory() {
        return Err(ShieldedError::LowOrderPeer);
    }
    let (tx_pk, recip_pk): (&[u8; 33], &[u8; 33]) = if holder_is_tx {
        (holder_public, peer_public)
    } else {
        (peer_public, holder_public)
    };

    // info = "TSPP/hpke/" || "TSPP/tx" || salt || u32_be(slot)
    let mut info = Vec::with_capacity(HPKE_PREFIX.len() + TX_LABEL.len() + 16 + 4);
    info.extend_from_slice(HPKE_PREFIX);
    info.extend_from_slice(TX_LABEL);
    info.extend_from_slice(salt);
    info.extend_from_slice(&slot.to_be_bytes());

    // okm = HKDF-SHA256(salt=∅, IKM = shared || tx_pk || recip_pk, L=44)
    let mut ikm = Vec::with_capacity(32 + 33 + 33);
    ikm.extend_from_slice(shared.as_bytes());
    ikm.extend_from_slice(tx_pk);
    ikm.extend_from_slice(recip_pk);
    let hk = Hkdf::<Sha256>::new(None, &ikm);
    let mut okm = [0u8; 44];
    hk.expand(&info, &mut okm).map_err(|_| ShieldedError::Hkdf)?;

    let key: [u8; 32] = okm[0..32].try_into().expect("okm[0..32]");
    let mut iv = [0u8; 16];
    iv[0..12].copy_from_slice(&okm[32..44]);
    iv[12..16].copy_from_slice(&2u32.to_be_bytes()); // spec: first block nonce||u32_be(2)

    let mut cipher = Ctr32BE::<Aes256>::new((&key).into(), &iv.into());
    let mut out = ciphertext.to_vec();
    cipher.apply_keystream(&mut out);
    Ok(out)
}

/// `0x04 || X25519(secret, 9)` — the tagged X25519Pubkey (spec: Glossary).
fn tagged_public(secret: &StaticSecret) -> [u8; 33] {
    let pk = PublicKey::from(secret);
    let mut out = [0u8; 33];
    out[0] = 0x04;
    out[1..33].copy_from_slice(pk.as_bytes());
    out
}

/// Validate a tagged X25519 public key from the wire (API payloads).
pub fn parse_tagged_public(bytes: &[u8]) -> Result<[u8; 33], ShieldedError> {
    if bytes.len() != 33 {
        return Err(ShieldedError::BadPublicLength(bytes.len()));
    }
    if bytes[0] != 0x04 {
        return Err(ShieldedError::BadPublicTag(bytes[0]));
    }
    let mut arr = [0u8; 33];
    arr.copy_from_slice(bytes);
    Ok(arr)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a TransactionViewingKey from a raw secret — the official
    /// vectors hand us the ephemeral secret directly rather than a
    /// (viewing key, nullifier) pair, so the hpke_utxo vector enters here.
    #[cfg(test)]
    impl TransactionViewingKey {
        fn from_raw_secret(bytes: [u8; 32]) -> Self {
            let secret = Zeroizing::new(StaticSecret::from(bytes));
            Self {
                public: tagged_public(&secret),
                secret,
            }
        }
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn vectors() -> serde_json::Value {
        let raw = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../test-fixtures/spr/key_derivation.json"),
        )
        .expect("official key_derivation.json vectors");
        serde_json::from_str(&raw).unwrap()
    }

    /// eddsa_rail: viewing_secret → tagged viewing_pubkey. (We skip the
    /// Ed25519 derivation-seed half by design — no signing in this app.)
    #[test]
    fn vector_viewing_secret_to_public_key() {
        let v = vectors();
        let rail = &v["eddsa_rail"];
        let secret = hex(rail["viewing_secret"].as_str().unwrap());
        let key = ViewingKey::from_bytes(&secret).unwrap();
        assert_eq!(
            key.public_key_bytes().to_vec(),
            hex(rail["viewing_pubkey"].as_str().unwrap()),
            "0x04 || X25519(secret, 9) must match the official vector"
        );
    }

    /// tx_viewing: viewing_secret + first_nullifier → tx_viewing_pubkey,
    /// through the full spec chain (view_root → tx_viewing_secret → sk).
    #[test]
    fn vector_transaction_viewing_key_derivation() {
        let v = vectors();
        let tx = &v["tx_viewing"];
        let viewing = ViewingKey::from_bytes(&hex(tx["viewing_secret"].as_str().unwrap())).unwrap();
        let nullifier: [u8; 32] = hex(tx["first_nullifier"].as_str().unwrap())
            .try_into()
            .unwrap();
        let tx_key = viewing.transaction_viewing_key(&nullifier).unwrap();
        assert_eq!(
            tx_key.public_key_bytes().to_vec(),
            hex(tx["tx_viewing_pubkey"].as_str().unwrap()),
            "tx viewing pubkey chain must match the official vector"
        );
    }

    /// hpke_utxo: the full AES Key derivation + AES-256-CTR decrypt path,
    /// sender side (raw ephemeral key) AND owner side (recipient secret
    /// against the published txViewingPk — the production sync path,
    /// exercising the base64 salt decode too).
    #[test]
    fn vector_hpke_decrypt_both_sides() {
        let v = vectors();
        let hpke = &v["hpke_utxo"];
        let recipient_secret: [u8; 32] = hex(hpke["recipient_secret"].as_str().unwrap())
            .try_into()
            .unwrap();
        let ephemeral_secret: [u8; 32] = hex(hpke["ephemeral_secret"].as_str().unwrap())
            .try_into()
            .unwrap();
        let salt: [u8; 16] = hex(hpke["salt"].as_str().unwrap()).try_into().unwrap();
        let slot = hpke["slot_index"].as_u64().unwrap() as u32;
        let plaintext = hex(hpke["plaintext"].as_str().unwrap());
        let ciphertext = hex(hpke["ciphertext"].as_str().unwrap());

        // Sender side: raw ephemeral tx key decrypts for the recipient.
        let tx_key = TransactionViewingKey::from_raw_secret(ephemeral_secret);
        let recipient_pk = ViewingKey::from_bytes(&recipient_secret)
            .unwrap()
            .public_key_bytes();
        let out = tx_key.decrypt_for(&recipient_pk, &salt, slot, &ciphertext).unwrap();
        assert_eq!(out, plaintext, "sender-side decrypt must match vector");

        // Owner side (the M4.5 production path): the recipient's viewing
        // key decrypts with the published txViewingPk; salt arrives base64.
        let owner = ViewingKey::from_bytes(&recipient_secret).unwrap();
        let salt_b64 = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            salt,
        );
        let out = owner
            .decrypt_slot(&tx_key.public_key_bytes(), &salt_b64, slot, &ciphertext)
            .unwrap();
        assert_eq!(out, plaintext, "owner-side decrypt must match vector");
    }

    #[test]
    fn rejects_low_order_and_bad_shapes() {
        let v = vectors();
        let hpke = &v["hpke_utxo"];
        let owner = ViewingKey::from_bytes(&[7u8; 32]).unwrap();
        // Wrong tag.
        let mut bad = [0u8; 33];
        bad[0] = 0x05;
        assert!(owner.decrypt_slot(&bad, "AAAAAAAAAAAAAAAAAAAAAA==", 0, b"x").is_err());
        // Low-order peer (u = 0) — contributory check must fire.
        let low = {
            let mut a = [0u8; 33];
            a[0] = 0x04;
            a
        };
        let err = owner
            .decrypt_slot(&low, "AAAAAAAAAAAAAAAAAAAAAA==", 0, b"x")
            .unwrap_err();
        assert!(matches!(err, ShieldedError::LowOrderPeer));
        // Salt that isn't 16 bytes after decode.
        let ct = hex(hpke["ciphertext"].as_str().unwrap());
        assert!(owner.decrypt_slot(&bad, "AAAA", 0, &ct).is_err());
        // Secret of the wrong length.
        assert!(ViewingKey::from_bytes(&[1u8; 16]).is_err());
    }

    /// Cross-implementation composition: the official TS SDK
    /// (@heliuslabs/zolana) encrypted this slot through its production
    /// encrypt path. Our decrypt must recover the plaintext, and our
    /// tx-viewing derivation must reproduce the SDK-published tx_viewing_pk.
    /// Random keys in the fixture — no owner material.
    #[test]
    fn sdk_composition_decrypt_and_tx_key_agree() {
        let raw = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../test-fixtures/spr/sdk_composition.json"),
        )
        .expect("sdk_composition.json fixture");
        let fx: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let alice_secret: [u8; 32] = hex(fx["aliceViewingSecretHex"].as_str().unwrap())
            .try_into()
            .unwrap();
        let bob_secret: [u8; 32] = hex(fx["bobViewingSecretHex"].as_str().unwrap())
            .try_into()
            .unwrap();
        let first_nullifier: [u8; 32] = hex(fx["firstNullifierHex"].as_str().unwrap())
            .try_into()
            .unwrap();
        let salt: [u8; 16] = hex(fx["saltHex"].as_str().unwrap()).try_into().unwrap();
        let slot = fx["slotIndex"].as_u64().unwrap() as u32;
        let tx_viewing_pk: [u8; 33] = hex(fx["txViewingPkHex"].as_str().unwrap())
            .try_into()
            .unwrap();
        let ciphertext = hex(fx["ciphertextHex"].as_str().unwrap());
        let plaintext = hex(fx["plaintextHex"].as_str().unwrap());

        // tx-viewing key derivation agrees cross-implementation.
        let alice = ViewingKey::from_bytes(&alice_secret).unwrap();
        let tx_key = alice.transaction_viewing_key(&first_nullifier).unwrap();
        assert_eq!(
            tx_key.public_key_bytes(),
            tx_viewing_pk,
            "Rust tx_viewing_pk must equal the SDK-derived key"
        );

        // Owner-side decrypt of SDK ciphertext (the production sync path).
        let bob = ViewingKey::from_bytes(&bob_secret).unwrap();
        let salt_b64 = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            salt,
        );
        let out = bob
            .decrypt_slot(&tx_viewing_pk, &salt_b64, slot, &ciphertext)
            .unwrap();
        assert_eq!(
            out, plaintext,
            "Rust decrypt of SDK-produced ciphertext must recover the plaintext"
        );
    }
}
