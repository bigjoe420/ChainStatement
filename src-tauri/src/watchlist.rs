//! M4.2 — watchlist: saved addresses re-checked on demand.
//!
//! Local-first: the list lives in `watchlist.json` under the app-data cache
//! dir (same place as the signature cache — OS app-data, never the repo).
//! A re-check is a signatures-only page of `getTransactionsForAddress` since
//! the last check — the light mode of the endpoint (no per-tx decode, no
//! metering burn like a full statement build). First check on a NEW watch
//! sets the baseline to now without paging history: watching a hot wallet
//! must not silently rebuild its entire ledger.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchedAddress {
    pub address: String,
    pub label: Option<String>,
    pub added_at_unix: i64,
    /// Baseline for the next check: activity AFTER this unix second counts
    /// as new. `None` until the first check establishes it.
    pub last_check_unix: Option<i64>,
    /// New-signature count reported by the most recent check.
    pub last_new_count: u64,
    /// "ok" or "error: …" — a failed check must not erase the baseline.
    pub last_check_status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WatchCheckResult {
    pub address: String,
    pub new_count: u64,
    /// True when this call only established the baseline (first check).
    pub baseline: bool,
    pub checked_at_unix: i64,
    /// Newest new signature, when any — the row the user probably wants to
    /// look at first.
    pub newest_signature: Option<String>,
    /// Items arrive page-ordered but the endpoint does not guarantee
    /// chronological order (F-07 taught us not to trust served order), so
    /// the newest is taken by blockTime max, not by array position.
    pub newest_block_time: Option<i64>,
}

fn watchlist_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("watchlist.json")
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct WatchlistFile {
    #[serde(default)]
    entries: Vec<WatchedAddress>,
}

pub fn load(cache_dir: &Path) -> Vec<WatchedAddress> {
    let path = watchlist_path(cache_dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<WatchlistFile>(&text)
        .map(|f| f.entries)
        .unwrap_or_default()
}

fn save(cache_dir: &Path, entries: &[WatchedAddress]) -> Result<(), String> {
    let path = watchlist_path(cache_dir);
    let file = WatchlistFile {
        entries: entries.to_vec(),
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| format!("watchlist encode: {e}"))?;
    std::fs::write(&path, text).map_err(|e| format!("cannot write watchlist: {e}"))
}

/// Insert or re-label. Address is already validated by the caller.
pub fn upsert(
    cache_dir: &Path,
    address: &str,
    label: Option<String>,
    now: i64,
) -> Result<Vec<WatchedAddress>, String> {
    let mut entries = load(cache_dir);
    match entries.iter_mut().find(|e| e.address == address) {
        Some(e) => {
            if label.is_some() {
                e.label = label;
            }
        }
        None => entries.push(WatchedAddress {
            address: address.to_string(),
            label,
            added_at_unix: now,
            last_check_unix: None,
            last_new_count: 0,
            last_check_status: "never checked".to_string(),
        }),
    }
    save(cache_dir, &entries)?;
    Ok(entries)
}

pub fn remove(cache_dir: &Path, address: &str) -> Result<Vec<WatchedAddress>, String> {
    let mut entries = load(cache_dir);
    entries.retain(|e| e.address != address);
    save(cache_dir, &entries)?;
    Ok(entries)
}

/// Record the outcome of a check against one entry (matched by address).
/// A failed check updates ONLY the status line — the baseline survives.
pub fn record_check(
    cache_dir: &Path,
    address: &str,
    checked_at: i64,
    new_count: u64,
    status: &str,
) -> Result<Vec<WatchedAddress>, String> {
    let mut entries = load(cache_dir);
    if let Some(e) = entries.iter_mut().find(|e| e.address == address) {
        if status.starts_with("error") {
            // Failed check: the baseline survives — only the status line and the
            // displayed "new" count update (stale counts must not linger).
            e.last_new_count = 0;
        } else {
            e.last_check_unix = Some(checked_at);
            e.last_new_count = new_count;
        }
        e.last_check_status = status.to_string();
    }
    save(cache_dir, &entries)?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "chainstatement-watchlist-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn upsert_add_then_relabel_keeps_baseline() {
        let dir = tempdir();
        let addr = "So11111111111111111111111111111111111111112";
        upsert(&dir, addr, None, 1000).unwrap();
        upsert(&dir, addr, Some("treasury".to_string()), 2000).unwrap();
        let entries = load(&dir);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label.as_deref(), Some("treasury"));
        assert_eq!(entries[0].added_at_unix, 1000, "re-label must not reset metadata");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn remove_only_removes_the_named_address() {
        let dir = tempdir();
        upsert(&dir, "addrAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", None, 1).unwrap();
        upsert(&dir, "addrBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB", None, 1).unwrap();
        let entries = remove(&dir, "addrAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA").unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].address.starts_with("addrBBBB"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn failed_check_preserves_the_baseline() {
        let dir = tempdir();
        let addr = "addrCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC";
        upsert(&dir, addr, None, 1).unwrap();
        // successful check at t=100 sets baseline
        record_check(&dir, addr, 100, 3, "ok").unwrap();
        // failed check at t=200 — baseline must stay 100
        record_check(&dir, addr, 200, 0, "error: network").unwrap();
        let entries = load(&dir);
        assert_eq!(entries[0].last_check_unix, Some(100));
        assert_eq!(entries[0].last_new_count, 0);
        assert!(entries[0].last_check_status.starts_with("error"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn corrupt_file_loads_as_empty_never_panics() {
        let dir = tempdir();
        std::fs::write(watchlist_path(&dir), "{ not json").unwrap();
        assert!(load(&dir).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
