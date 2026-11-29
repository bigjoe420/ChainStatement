//! Demo modes (M3.3): self-contained statement bundles embedded in the
//! binary, so a demo never touches the network and never burns a single
//! Helius credit — deterministic, instant, and it works on a machine
//! with no API key configured.
//!
//! The fixture JSON files are GENERATED ARTIFACTS, not hand-written data:
//! `tests/demo_fixtures.rs` has the regeneration commands (one offline
//! from the shape corpus, one live from the documented sample wallet via
//! the decode cache). Provenance and lineage live in
//! `demo-fixtures/NOTICE.md` and in each bundle's `provenance` field —
//! the UI shows it, demo data never pretends to be a live fetch.

use serde::{Deserialize, Serialize};

use crate::statement::Statement;

/// Everything the UI needs to render one demo: the same shape
/// `generate_statement` returns, plus header-balance and honest
/// provenance metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DemoBundle {
    /// Short label for buttons/badges, e.g. "Devnet fixture".
    pub label: String,
    /// Network badge text, e.g. "devnet" | "mainnet-beta".
    pub network: String,
    pub address: String,
    /// Header balance as of `captured_at_unix` (snapshot, not live).
    pub balance_sol: f64,
    pub captured_at_unix: i64,
    /// One honest line about where this data came from. Shown in the UI.
    pub provenance: String,
    pub statements: Vec<Statement>,
}

const DEVNET_FIXTURE: &str = include_str!("../demo-fixtures/devnet.json");
const SAMPLE_FIXTURE: &str = include_str!("../demo-fixtures/sample.json");

/// Load an embedded demo bundle. Pure local parse — no provider, no
/// config, no metered anything. Fails loudly (never a fake statement)
/// if a fixture is corrupt or missing from the build.
pub fn load_demo(kind: &str) -> Result<DemoBundle, String> {
    let raw = match kind {
        "devnet-fixture" => DEVNET_FIXTURE,
        "mainnet-sample" => SAMPLE_FIXTURE,
        other => return Err(format!("unknown demo kind: {other}")),
    };
    serde_json::from_str(raw).map_err(|e| format!("demo fixture is corrupt: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_demo_fixtures_embed_and_parse() {
        for (kind, expect_network) in [
            ("devnet-fixture", "devnet"),
            ("mainnet-sample", "mainnet-beta"),
        ] {
            let b = load_demo(kind).unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert_eq!(b.network, expect_network);
            assert!(!b.address.is_empty());
            assert!(!b.provenance.is_empty());
            assert!(!b.statements.is_empty(), "{kind} has periods");
            // Period accounting must be internally consistent:
            // close == open + sum(entry amounts).
            for s in &b.statements {
                let sum: f64 = s.entries.iter().map(|e| e.amount_sol).sum();
                assert!(
                    (s.close_balance_sol - (s.open_balance_sol + sum)).abs() < 1e-9,
                    "{kind} {:04}-{:02}: close {} != open {} + movement {}",
                    s.period.year,
                    s.period.month,
                    s.close_balance_sol,
                    s.open_balance_sol,
                    sum
                );
            }
            // Header balance sanity. For the synthetic devnet fixture the
            // snapshot balance IS the newest close (full corpus, nothing
            // unobserved). For the mainnet sample the header is a live
            // point-in-time read — the window-derived close can legitimately
            // differ (pre-window activity), so only sanity-check it.
            let newest = b.statements.last().unwrap();
            if kind == "devnet-fixture" {
                assert!(
                    (b.balance_sol - newest.close_balance_sol).abs() < 1e-9,
                    "{kind}: header balance must equal the newest period close"
                );
            } else {
                assert!(
                    b.balance_sol.is_finite() && b.balance_sol >= 0.0,
                    "{kind}: header balance must be a sane snapshot value"
                );
            }
        }
    }
}
