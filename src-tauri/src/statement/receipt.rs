//! Per-transaction Proof-of-Payment receipts (M4.6, public-tx path).
//!
//! One receipt = one ledger entry, packaged so an accountant or auditor
//! can verify a single payment without seeing the wallet's full history:
//! a printable HTML receipt plus a verifiable JSON bundle. The bundle is
//! versioned, canonically encoded, and carries a SHA-256 checksum over
//! itself (L18: checksum any persisted record format from day one) —
//! tampering with any field breaks verification.
//!
//! Everything is built from the statement the frontend already holds:
//! zero provider calls, zero metered credits, works for demo bundles.
//! The M4.6 shielded half adds ONE lazy, per-click lookup: the SPR
//! `getShieldedTransactionsBySignature` probe that attaches the ring's
//! `txViewingPk` evidence to rows that have a retrievable shielded entry.
//! Absence of shielded data is never proof a tx was public (F-06: the SPR
//! index stops serving aged entries) — the receipt says so explicitly.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ledger::{EntryKind, TokenDelta};

use super::{Statement, StatementPeriod};

/// Bumped if the bundle fields ever change shape. The checksum pins the
/// exact encoding, so a schema bump invalidates old checksums honestly.
pub const RECEIPT_SCHEMA: &str = "chainstatement-receipt@1";

/// Chain the receipts are proven against. Public-tx path is mainnet-only
/// for now (the live provider is mainnet; devnet arrives with fixtures).
pub const RECEIPT_NETWORK: &str = "solana-mainnet-beta";

#[derive(Debug, thiserror::Error)]
pub enum ReceiptError {
    #[error("no transaction with signature {0} in this statement period")]
    NotFound(String),
    #[error("receipt serialization failed: {0}")]
    Json(#[from] serde_json::Error),
    #[error("system clock: {0}")]
    SystemTime(#[from] std::time::SystemTimeError),
}

/// The single payment being proven. Field-for-field the ledger entry —
/// the receipt never carries more or less than the statement row did.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptEntry {
    pub signature: String,
    pub slot: u64,
    pub timestamp: i64,
    pub kind: EntryKind,
    pub description: String,
    /// Net native SOL delta from the account's perspective (negative = out).
    pub amount_sol: f64,
    pub fee_sol: f64,
    /// Running balance after this entry, derived from the ledger window.
    pub balance_after_sol: f64,
    pub token_deltas: Vec<TokenDelta>,
}

/// Shielded-ring evidence for one row (M4.6 shielded half). Attached only
/// when the SPR index serves the tx's shielded entry at receipt time. The
/// payload stays ENCRYPTED — local decryption is M4.5; this receipt carries
/// exactly what an auditor needs to verify the ring data, nothing more.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptShielded {
    /// The transaction viewing key — what an auditor verifies the ring
    /// outputs against. NOT a spending key; safe to publish on a receipt.
    pub tx_viewing_pk: String,
    pub salt: String,
    pub event_index: u64,
    pub output_count: u64,
    pub nullifier_count: u64,
    pub proofless: bool,
    /// Honest scope note, printed on the receipt.
    pub note: String,
}

impl ReceiptShielded {
    pub const NOTE: &'static str = "Encrypted ring outputs observed on this transaction. Amounts stay sealed — local decryption with the recipient's viewing key ships with the M4.5 Shielded Vault. This receipt carries the verification keys and output structure only.";
}

/// How a third party re-verifies this receipt against the chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptVerification {
    /// Human view of the exact transaction.
    pub explorer_url: String,
    /// Machine view: any Solana JSON-RPC `getTransaction` with the
    /// signature, commitment `confirmed`.
    pub rpc_method: String,
    pub commitment: String,
    pub steps: Vec<String>,
}

/// The verifiable bundle: statement context + the entry + verification
/// instructions + a checksum over the whole thing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptBundle {
    pub schema: String,
    pub network: String,
    pub account: String,
    pub period: StatementPeriod,
    pub generated_at_unix: i64,
    /// 1-based position of this entry inside the period.
    pub entry_index: u64,
    pub entry_count: u64,
    pub open_balance_sol: f64,
    pub close_balance_sol: f64,
    pub open_balance_partial: bool,
    pub receipt: ReceiptEntry,
    pub verification: ReceiptVerification,
    /// Shielded-ring evidence (M4.6 shielded half). Absent for public-only
    /// transactions AND when the SPR index no longer serves the entry
    /// (F-06) — absence is never proof of "not shielded". Skipped entirely
    /// when None, so public receipts keep the schema-@1 encoding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shielded: Option<ReceiptShielded>,
    /// True when the statement's opening balance was anchored to a live
    /// on-chain balance read (windowed statements). The balance figures in
    /// this bundle are then true on-chain balances, not window-relative.
    /// Skipped when false so pre-anchor schema-@1 bundles re-verify
    /// byte-identically.
    #[serde(default, skip_serializing_if = "is_false")]
    pub open_balance_anchored: bool,
    /// SHA-256 hex of the canonical encoding of this bundle with
    /// `checksum` set to "" — see `canonical_checksum` and the
    /// verification.steps for the exact cross-language recipe.
    /// Recompute and compare to verify.
    pub checksum: String,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Where the two receipt files landed on disk.
#[derive(Debug, Serialize)]
pub struct ReceiptPaths {
    pub html: String,
    pub json: String,
    /// True when ring evidence was attached (the SPR index served the
    /// tx's shielded entry at click time). Lets the UI say so honestly.
    pub shielded: bool,
}

/// Build a receipt bundle for one entry of a statement, checksum included.
pub fn build_receipt(
    statement: &Statement,
    signature: &str,
    generated_at_unix: i64,
) -> Result<ReceiptBundle, ReceiptError> {
    build_receipt_with_shielded(statement, signature, generated_at_unix, None)
}

/// M4.6 shielded half: same receipt, plus ring evidence when the SPR index
/// serves the tx's shielded entry at click time. `shielded: None` yields
/// byte-identical output to `build_receipt`.
pub fn build_receipt_with_shielded(
    statement: &Statement,
    signature: &str,
    generated_at_unix: i64,
    shielded: Option<ReceiptShielded>,
) -> Result<ReceiptBundle, ReceiptError> {
    let idx = statement
        .entries
        .iter()
        .position(|e| e.signature == signature)
        .ok_or_else(|| ReceiptError::NotFound(signature.to_string()))?;
    let e = &statement.entries[idx];

    let mut steps = vec![
        "Open explorer_url (or call getTransaction with the signature at commitment=confirmed) — the transaction, its slot, and its block time must exist and match the receipt fields.".to_string(),
        "Confirm the account's net SOL movement in the transaction matches amount_sol, and that the network fee matches fee_sol.".to_string(),
        "Recompute the checksum: take this bundle with checksum=\"\" and serialize it as compact JSON (no whitespace) in file field order, with every NON-INTEGER number replaced by its fixed 9-decimal rendering (Rust format \"{:.9}\", C/Python printf \"%.9f\") — integer fields stay bare integers. SHA-256 the UTF-8 bytes; the hex digest must equal checksum. (Floats are pinned to 9 decimals because raw JSON float text differs across serializers: Python prints -5e-06 where Rust prints -0.000005. The 9-decimal form is identical everywhere.)".to_string(),
    ];
    if shielded.is_some() {
        steps.push("Verify the shielded ring data: call getShieldedTransactionsBySignature (Helius Privacy Rings, /v1/spr path) with this signature — the returned entry's txViewingPk, salt, and output-slot count must match the shielded fields. (If the endpoint returns no entry, the index may have aged out — F-06 — which proves nothing either way.)".to_string());
    }

    let mut bundle = ReceiptBundle {
        schema: RECEIPT_SCHEMA.into(),
        network: RECEIPT_NETWORK.into(),
        account: statement.address.clone(),
        period: statement.period,
        generated_at_unix,
        entry_index: idx as u64 + 1,
        entry_count: statement.entries.len() as u64,
        open_balance_sol: statement.open_balance_sol,
        close_balance_sol: statement.close_balance_sol,
        open_balance_partial: statement.open_balance_partial,
        receipt: ReceiptEntry {
            signature: e.signature.clone(),
            slot: e.slot,
            timestamp: e.timestamp,
            kind: e.kind,
            description: e.description.clone(),
            amount_sol: e.amount_sol,
            fee_sol: e.fee_sol,
            balance_after_sol: e.balance_after_sol,
            token_deltas: e.amount_tokens.clone(),
        },
        verification: ReceiptVerification {
            explorer_url: format!("https://explorer.solana.com/tx/{}", e.signature),
            rpc_method: "getTransaction".into(),
            commitment: "confirmed".into(),
            steps,
        },
        shielded,
        open_balance_anchored: statement.open_balance_anchored,
        checksum: String::new(),
    };
    bundle.checksum = canonical_checksum(&bundle)?;
    Ok(bundle)
}

/// Recompute the checksum over a bundle as received. Tamper-evidence:
/// any field edit without re-checksumming fails this check.
pub fn verify_checksum(bundle: &ReceiptBundle) -> bool {
    match canonical_checksum(bundle) {
        Ok(computed) => computed == bundle.checksum,
        Err(_) => false,
    }
}

/// Canonical encoding for the checksum (documented verbatim in the
/// bundle's verification.steps, so any language can reproduce it):
/// compact JSON in file field order, no whitespace, every NON-INTEGER
/// number pinned to fixed 9 decimals. Raw JSON float text is
/// serializer-dependent (Python emits -5e-06, Rust -0.000005) — the
/// fixed-decimal form is the only cross-language representation, and
/// 9 decimals is exactly SOL's native precision.
fn canonical_checksum(bundle: &ReceiptBundle) -> Result<String, ReceiptError> {
    let mut cleared = bundle.clone();
    cleared.checksum.clear();
    let mut value = serde_json::to_value(&cleared)?;
    canonicalize_numbers(&mut value);
    let canonical = serde_json::to_string(&value)?;
    Ok(sha256_hex(canonical.as_bytes()))
}

fn canonicalize_numbers(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Array(a) => {
            for item in a {
                canonicalize_numbers(item);
            }
        }
        serde_json::Value::Object(o) => {
            for (_, item) in o.iter_mut() {
                canonicalize_numbers(item);
            }
        }
        serde_json::Value::Number(n) => {
            if !n.is_i64() && !n.is_u64() {
                if let Some(f) = n.as_f64() {
                    *v = serde_json::Value::String(format!("{f:.9}"));
                }
            }
        }
        _ => {}
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The verifiable bundle as pretty JSON — the file an auditor keeps.
pub fn receipt_to_json(bundle: &ReceiptBundle) -> Result<String, ReceiptError> {
    Ok(serde_json::to_string_pretty(bundle)?)
}

/// Printable receipt — paper-white like the statement export, with a
/// verification block an accountant can follow without this app.
pub fn receipt_to_html(bundle: &ReceiptBundle) -> Result<String, ReceiptError> {
    let e = &bundle.receipt;
    let dt = chrono::DateTime::<chrono::Utc>::from_timestamp(e.timestamp, 0);
    let date = dt
        .map(|d| d.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| e.timestamp.to_string());
    let generated = chrono::DateTime::<chrono::Utc>::from_timestamp(bundle.generated_at_unix, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| bundle.generated_at_unix.to_string());
    let signed = if e.amount_sol < 0.0 {
        format!("−{:.9}", -e.amount_sol)
    } else {
        format!("+{:.9}", e.amount_sol)
    };

    let tokens = if e.token_deltas.is_empty() {
        String::new()
    } else {
        let rows: String = e
            .token_deltas
            .iter()
            .map(|t| {
                format!(
                    "<tr><td>{}</td><td>{}</td><td class='num'>{}{}</td></tr>",
                    html_escape(t.symbol.as_deref().unwrap_or(&t.mint)),
                    html_escape(&t.mint),
                    if t.amount < 0.0 { "−" } else { "+" },
                    t.amount.abs(),
                )
            })
            .collect();
        format!("<h2>Token movement</h2><table><thead><tr><th>Asset</th><th>Mint</th><th class='num'>Amount</th></tr></thead><tbody>{rows}</tbody></table>")
    };

    let partial_note = if bundle.open_balance_partial {
        " <em>(window starts mid-period — opening balance is a partial ledger read)</em>"
    } else if bundle.open_balance_anchored {
        " <em>(opening balance anchored to an on-chain balance read)</em>"
    } else {
        ""
    };

    let shielded_html = match &bundle.shielded {
        Some(s) => format!(
            "<h2>Shielded ring data</h2><table><tbody>\
<tr><th>Transaction viewing key</th><td class='mono'>{vpk}</td></tr>\
<tr><th>Salt</th><td class='mono'>{salt}</td></tr>\
<tr><th>Event index</th><td>{event}</td></tr>\
<tr><th>Encrypted outputs</th><td>{outputs}</td></tr>\
<tr><th>Nullifiers</th><td>{nullifiers}</td></tr>\
<tr><th>Proofless</th><td>{proofless}</td></tr>\
</tbody></table><p class='note'>{note}</p>",
            vpk = html_escape(&s.tx_viewing_pk),
            salt = html_escape(&s.salt),
            event = s.event_index,
            outputs = s.output_count,
            nullifiers = s.nullifier_count,
            proofless = s.proofless,
            note = html_escape(&s.note),
        ),
        None => String::new(),
    };

    let steps: String = bundle
        .verification
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| format!("<li>{}</li>", html_escape(&format!("{}. {}", i + 1, s))))
        .collect();

    Ok(format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Proof of Payment — {}</title>
<style>
body {{ font-family: 'IBM Plex Mono', monospace; max-width: 780px; margin: 2rem auto; color: #1a2433; padding: 0 1rem; }}
h1 {{ font-size: 1.1rem; letter-spacing: .15em; text-transform: uppercase; border-bottom: 2px solid #0b1b33; padding-bottom: .5rem; }}
h2 {{ font-size: .8rem; letter-spacing: .12em; text-transform: uppercase; color: #556; margin-top: 1.5rem; }}
table {{ width: 100%; border-collapse: collapse; font-size: .8rem; }}
th, td {{ border-bottom: 1px solid #d8dce3; padding: .35rem .5rem; text-align: left; vertical-align: top; }}
.num {{ text-align: right; font-variant-numeric: tabular-nums; }}
.mono {{ font-size: .68rem; word-break: break-all; }}
.amt {{ font-size: 1.3rem; font-weight: 600; }}
.out {{ color: #8a1f2d; }} .in {{ color: #166534; }}
.note {{ font-size: .7rem; color: #667; }}
ol {{ font-size: .75rem; line-height: 1.5; padding-left: 1.3rem; }}
a {{ color: #0b1b33; }}
@media print {{ body {{ margin: 0; }} }}
</style></head><body>
<h1>Proof of Payment</h1>
<p class="note">ChainStatement · {network} · generated {generated} · schema {schema}</p>
<h2>Payment</h2>
<table><tbody>
<tr><th>Date</th><td>{date}</td></tr>
<tr><th>Account</th><td class='mono'>{account}</td></tr>
<tr><th>Description</th><td>{description}</td></tr>
<tr><th>Type</th><td>{kind}</td></tr>
<tr><th>Amount</th><td class='amt {dir}'>{signed} SOL</td></tr>
<tr><th>Network fee</th><td>{fee:.9} SOL</td></tr>
<tr><th>Slot</th><td>{slot}</td></tr>
<tr><th>Signature</th><td class='mono'>{signature}</td></tr>
</tbody></table>
{tokens}
<h2>Statement context</h2>
<table><tbody>
<tr><th>Period</th><td>{year:04}-{month:02}</td></tr>
<tr><th>Entry</th><td>{index} of {count}</td></tr>
<tr><th>Opening balance</th><td class='num'>{open:.9} SOL{partial_note}</td></tr>
<tr><th>Balance after this entry</th><td class='num'>{after:.9} SOL (derived from the ledger window)</td></tr>
<tr><th>Closing balance</th><td class='num'>{close:.9} SOL</td></tr>
</tbody></table>
{shielded_html}
<h2>Verify independently</h2>
<p class="mono">Transaction: <a href="{explorer_url}">{explorer_url}</a></p>
<ol>{steps}</ol>
<p class="mono">checksum (SHA-256): {checksum}</p>
<p class="note">This receipt proves one payment on a public ledger. Verify it
against the chain before relying on it — that is what the signature is for.</p>
</body></html>"#,
        html_escape(&e.signature),
        network = html_escape(&bundle.network),
        generated = html_escape(&generated),
        schema = html_escape(&bundle.schema),
        date = html_escape(&date),
        account = html_escape(&bundle.account),
        description = html_escape(&e.description),
        kind = html_escape(&format!("{:?}", e.kind)),
        dir = if e.amount_sol < 0.0 { "out" } else { "in" },
        signed = signed,
        fee = e.fee_sol,
        slot = e.slot,
        signature = html_escape(&e.signature),
        tokens = tokens,
        year = bundle.period.year,
        month = bundle.period.month,
        index = bundle.entry_index,
        count = bundle.entry_count,
        open = bundle.open_balance_sol,
        partial_note = partial_note,
        shielded_html = shielded_html,
        after = e.balance_after_sol,
        close = bundle.close_balance_sol,
        steps = steps,
        explorer_url = html_escape(&bundle.verification.explorer_url),
        checksum = html_escape(&bundle.checksum),
    ))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::{EntryKind, LedgerEntry, TokenDelta};

    fn statement() -> Statement {
        Statement {
            address: "Ay1xEM28JcLUkEgVW15wQFRrXtZgkeDxo9wrEuFSFSNH".into(),
            period: StatementPeriod { year: 2026, month: 11 },
            open_balance_sol: 1.5,
            close_balance_sol: 1.4,
            open_balance_partial: false,
            open_balance_anchored: false,
            entries: vec![LedgerEntry {
                timestamp: 1_762_000_000,
                slot: 320_441_900,
                signature: "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111".into(),
                kind: EntryKind::TransferOut,
                description: "Paid vendor invoice".into(),
                amount_sol: -0.1,
                amount_tokens: vec![TokenDelta {
                    mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v".into(),
                    symbol: Some("USDC".into()),
                    amount: -25.0,
                }],
                fee_sol: 0.000005,
                counterparty: None,
                ring_registered: None,
                balance_after_sol: 1.4,
            }],
        }
    }

    #[test]
    fn builds_bundle_with_verifying_checksum() {
        let b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        assert_eq!(b.schema, RECEIPT_SCHEMA);
        assert_eq!(b.network, RECEIPT_NETWORK);
        assert_eq!(b.entry_index, 1);
        assert_eq!(b.entry_count, 1);
        assert!(verify_checksum(&b));
        assert!(b.verification.explorer_url.contains("/tx/5KTestSignature"));
    }

    #[test]
    fn checksum_is_stable_known_answer() {
        // Pins the canonical encoding (L18): if a field is added, renamed,
        // or reordered, this digest changes and the test screams.
        let b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        assert_eq!(
            b.checksum,
            "03cfb6d6a09c0d29b2a2eab10ae3d678de3781d62de1c69bb7e9a18f3476b28c"
        );
    }

    #[test]
    fn canonical_form_pins_floats_to_nine_decimals() {
        // The cross-language contract (see verification.steps): integers
        // stay bare, floats become fixed 9-decimal strings.
        let mut v = serde_json::json!({"i": 7, "f": -0.000005, "big": 320441900, "nested": [{"x": 1.5}]});
        super::canonicalize_numbers(&mut v);
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            r#"{"i":7,"f":"-0.000005000","big":320441900,"nested":[{"x":"1.500000000"}]}"#
        );
    }

    #[test]
    fn tampering_breaks_verification() {
        let mut b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        b.receipt.amount_sol = -0.01; // cooked books
        assert!(!verify_checksum(&b));
    }

    #[test]
    fn json_roundtrip_preserves_verification() {
        let b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        let parsed: ReceiptBundle = serde_json::from_str(&receipt_to_json(&b).unwrap()).unwrap();
        assert!(verify_checksum(&parsed));
    }

    #[test]
    fn unknown_signature_is_a_clean_error() {
        let err = build_receipt(&statement(), "nope", 1_762_100_000).unwrap_err();
        assert!(err.to_string().contains("nope"));
    }

    fn shielded_evidence() -> ReceiptShielded {
        ReceiptShielded {
            tx_viewing_pk: "BOP9u/X3TGpU3rM+hv3T4WngCphDcowWQDKIC/ZqK3gH".into(),
            salt: "w1HG4IspgkY2JxMc4I94JA==".into(),
            event_index: 0,
            output_count: 2,
            nullifier_count: 1,
            proofless: false,
            note: ReceiptShielded::NOTE.into(),
        }
    }

    #[test]
    fn shielded_attach_verifies_and_adds_spr_step() {
        let b = build_receipt_with_shielded(
            &statement(),
            "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111",
            1_762_100_000,
            Some(shielded_evidence()),
        )
        .unwrap();
        let s = b.shielded.as_ref().expect("shielded evidence attached");
        assert_eq!(s.tx_viewing_pk, "BOP9u/X3TGpU3rM+hv3T4WngCphDcowWQDKIC/ZqK3gH");
        assert!(verify_checksum(&b));
        assert_eq!(b.verification.steps.len(), 4, "SPR step appended");
        assert!(b.verification.steps[3].contains("getShieldedTransactionsBySignature"));
    }

    #[test]
    fn shielded_json_roundtrip_preserves_checksum() {
        let b = build_receipt_with_shielded(
            &statement(),
            "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111",
            1_762_100_000,
            Some(shielded_evidence()),
        )
        .unwrap();
        let parsed: ReceiptBundle =
            serde_json::from_str(&receipt_to_json(&b).unwrap()).unwrap();
        assert!(verify_checksum(&parsed));
        assert!(parsed.shielded.is_some());
    }

    #[test]
    fn public_receipt_omits_shielded_field_entirely() {
        // Old bundles must keep parsing, and new public receipts must not
        // grow a "shielded": null — the schema-@1 encoding stays byte-stable.
        let b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        let json = receipt_to_json(&b).unwrap();
        assert!(!json.contains("shielded"));
        let parsed: ReceiptBundle = serde_json::from_str(&json).unwrap();
        assert!(parsed.shielded.is_none());
    }

    #[test]
    fn tampering_with_shielded_evidence_breaks_checksum() {
        let mut b = build_receipt_with_shielded(
            &statement(),
            "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111",
            1_762_100_000,
            Some(shielded_evidence()),
        )
        .unwrap();
        b.shielded.as_mut().unwrap().output_count = 99; // cooked ring data
        assert!(!verify_checksum(&b));
    }

    #[test]
    fn html_renders_shielded_section_when_present() {
        let b = build_receipt_with_shielded(
            &statement(),
            "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111",
            1_762_100_000,
            Some(shielded_evidence()),
        )
        .unwrap();
        let html = receipt_to_html(&b).unwrap();
        assert!(html.contains("Shielded ring data"));
        assert!(html.contains("BOP9u/X3TGpU3rM"));
        assert!(!html.contains("Transaction viewing key</th><td class='mono'></td>"));
    }

    #[test]
    fn html_omits_shielded_section_for_public_rows() {
        let b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        let html = receipt_to_html(&b).unwrap();
        assert!(!html.contains("Shielded ring data"));
    }

    #[test]
    fn pre_anchor_bundle_without_the_field_still_verifies() {
        // A schema-@1 receipt saved BEFORE the anchored flag existed must
        // parse (serde default) and re-verify byte-identically: the absent
        // field serializes absent again, so the canonical bytes — and the
        // checksum — are untouched.
        let b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        let json = receipt_to_json(&b).unwrap();
        assert!(!json.contains("open_balance_anchored"));
        let parsed: ReceiptBundle = serde_json::from_str(&json).unwrap();
        assert!(verify_checksum(&parsed));
        assert!(!parsed.open_balance_anchored);
    }

    #[test]
    fn anchored_receipt_carries_flag_and_verifies() {
        let mut s = statement();
        s.open_balance_anchored = true;
        let b = build_receipt(&s, "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        assert!(b.open_balance_anchored);
        assert!(verify_checksum(&b));
        let json = receipt_to_json(&b).unwrap();
        assert!(json.contains("\"open_balance_anchored\": true"));
        let parsed: ReceiptBundle = serde_json::from_str(&json).unwrap();
        assert!(verify_checksum(&parsed));
        // And the HTML says so next to the opening balance.
        assert!(receipt_to_html(&b).unwrap().contains("anchored to an on-chain balance read"));
    }

    #[test]
    fn html_carries_evidence_and_verification() {        let b = build_receipt(&statement(), "5KTestSignature1111111111111111111111111111111111111111111111111111111111111111111", 1_762_100_000).unwrap();
        let html = receipt_to_html(&b).unwrap();
        assert!(html.contains("Proof of Payment"));
        assert!(html.contains("5KTestSignature"));
        assert!(html.contains("explorer.solana.com/tx/"));
        assert!(html.contains("checksum (SHA-256)"));
        assert!(html.contains("USDC"));
    }
}
