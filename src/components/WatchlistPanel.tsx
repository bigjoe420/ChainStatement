import { useCallback, useEffect, useRef, useState } from "react";
import { watchAdd, watchCheck, watchList, watchRemove, type WatchedAddress, type WatchCheckResult } from "../lib/tauri";
import { truncAddress } from "../lib/format";

interface Props {
  /** Load a watched address as the main statement view. */
  onLookup: (address: string) => void;
  onError: (message: string) => void;
}

/**
 * M4.2 — watchlist. Saved addresses re-checked on demand; a check is cheap
 * by construction (signatures-only history mode, paged only for activity
 * since the last check — a re-check never re-reads history). The first
 * check establishes the baseline instead of reporting "everything since
 * genesis" as new. Clicking an entry loads it as the main statement.
 *
 * Everything lives in local app data; nothing is pushed anywhere.
 */
export default function WatchlistPanel({ onLookup, onError }: Props) {
  const [entries, setEntries] = useState<WatchedAddress[]>([]);
  const [open, setOpen] = useState(false);
  const [address, setAddress] = useState("");
  const [label, setLabel] = useState("");
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState<string | null>(null);
  const [lastCheck, setLastCheck] = useState<WatchCheckResult | null>(null);
  const [auto, setAuto] = useState(() => localStorage.getItem("chainstatement.watchAuto") === "1");
  const entriesRef = useRef<WatchedAddress[]>([]);
  entriesRef.current = entries;

  const refresh = useCallback(async () => {
    try {
      setEntries(await watchList());
    } catch (e) {
      onError(String(e));
    }
  }, [onError]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    localStorage.setItem("chainstatement.watchAuto", auto ? "1" : "0");
  }, [auto]);

  /**
   * M4.3 — alerts, local-first: with auto on, every watched address is
   * re-checked on an interval while the app is open. Webhook delivery was
   * rejected deliberately — it needs a public URL/relay the read-only app
   * doesn't have, and F-06/F-07 put Helius delivery reliability in question.
   * Each tick is one signatures-only, since-baseline page per address: the
   * same cheap call the manual button makes.
   */
  useEffect(() => {
    if (!auto) return;
    let cancelled = false;
    const tick = async () => {
      for (const e of entriesRef.current) {
        if (cancelled) return;
        setChecking(e.address);
        try {
          await watchCheck(e.address);
        } catch {
          // Failure is recorded on the entry's status line by the backend.
        }
      }
      if (cancelled) return;
      setChecking(null);
      try {
        setEntries(await watchList());
      } catch {
        /* keep last-known list */
      }
    };
    const first = setTimeout(() => void tick(), 15_000);
    const interval = setInterval(() => void tick(), 5 * 60_000);
    return () => {
      cancelled = true;
      clearTimeout(first);
      clearInterval(interval);
    };
  }, [auto]);

  const add = async () => {
    if (!address.trim()) return;
    setBusy(true);
    try {
      setEntries(await watchAdd(address.trim(), label.trim() || null));
      setAddress("");
      setLabel("");
      setOpen(false);
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (addr: string) => {
    try {
      setEntries(await watchRemove(addr));
      if (lastCheck?.address === addr) setLastCheck(null);
    } catch (e) {
      onError(String(e));
    }
  };

  const check = async (addr: string) => {
    setChecking(addr);
    try {
      setLastCheck(await watchCheck(addr));
      setEntries(await watchList());
    } catch (e) {
      // The backend records the failure against the entry; surface the line.
      onError(String(e));
      setEntries(await watchList().catch(() => entries));
    } finally {
      setChecking(null);
    }
  };

  const statusLine = (e: WatchedAddress): string => {
    if (e.last_check_status.startsWith("error")) return e.last_check_status;
    if (e.last_check_status === "never checked") return "not checked yet";
    if (e.last_new_count > 0) return `${e.last_new_count} new`;
    if (e.last_check_unix) return `quiet since ${new Date(e.last_check_unix * 1000).toLocaleDateString()}`;
    return "not checked yet";
  };

  return (
    <div className="px-3">
      <span className="flex items-center justify-between px-2 pb-1.5">
        <p className="text-2xs font-semibold uppercase tracking-[0.14em] text-white/35">
          Watchlist
        </p>
        <button
          onClick={() => setAuto((v) => !v)}
          title={
            auto
              ? "Auto-check is on — every watched address re-checks every 5 min while the app is open"
              : "Turn on auto-check: re-check watched addresses every 5 min while the app is open"
          }
          className="flex items-center gap-1 text-2xs font-semibold uppercase tracking-wide transition"
        >
          <span className={auto ? "text-emerald-300" : "text-white/30 hover:text-white/60"}>
            auto
          </span>
          <span
            className={`relative h-3.5 w-7 rounded-full transition ${
              auto ? "bg-emerald-400/70" : "bg-white/15"
            }`}
          >
            <span
              className={`absolute top-0.5 h-2.5 w-2.5 rounded-full bg-white transition-all ${
                auto ? "left-4" : "left-0.5"
              }`}
            />
          </span>
        </button>
      </span>

      {entries.length > 0 && (
        <ul className="space-y-1.5">
          {entries.map((e) => {
            const isError = e.last_check_status.startsWith("error");
            const isNew = !isError && e.last_new_count > 0;
            return (
              <li
                key={e.address}
                className="group rounded-lg bg-portal-navyHi px-3 py-2 ring-1 ring-white/10 transition hover:ring-white/25"
              >
                <span className="flex items-center justify-between gap-2">
                  <button
                    onClick={() => onLookup(e.address)}
                    title={`Load ${e.address} as the statement view`}
                    className="min-w-0 flex-1 text-left"
                  >
                    <span className="block truncate text-sm font-medium">
                      {e.label ?? truncAddress(e.address)}
                    </span>
                    {e.label && (
                      <span className="mt-0.5 block font-mono text-2xs text-white/45">
                        {truncAddress(e.address)}
                      </span>
                    )}
                    <span
                      className={`mt-0.5 block text-2xs ${
                        isError
                          ? "text-rose-300/80"
                          : isNew
                            ? "font-semibold text-emerald-300"
                            : "text-white/35"
                      }`}
                    >
                      {checking === e.address
                        ? "checking…"
                        : statusLine(e)}
                    </span>
                  </button>
                  <span className="flex shrink-0 flex-col items-end gap-1">
                    <button
                      onClick={() => void check(e.address)}
                      disabled={checking !== null}
                      title="Re-check for activity since the last check"
                      className="rounded-md bg-solana-green/80 px-2 py-0.5 text-2xs font-semibold text-portal-navy transition hover:bg-solana-green disabled:opacity-40"
                    >
                      {checking === e.address ? "…" : "check"}
                    </button>
                    <button
                      onClick={() => void remove(e.address)}
                      title="Remove from watchlist"
                      className="text-2xs text-white/30 transition hover:text-white/70"
                    >
                      ✕
                    </button>
                  </span>
                </span>
              </li>
            );
          })}
        </ul>
      )}

      {lastCheck && !lastCheck.baseline && lastCheck.new_count > 0 && (
        <p className="mt-2 px-2 text-2xs leading-relaxed text-emerald-300/80">
          {lastCheck.new_count} new signature{lastCheck.new_count === 1 ? "" : "s"} on{" "}
          {truncAddress(lastCheck.address)} — click the entry to load it.
        </p>
      )}

      {open ? (
        <div className="mt-2 space-y-1.5 rounded-lg bg-portal-navyHi px-3 py-2.5 ring-1 ring-white/10">
          <input
            type="text"
            autoFocus
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void add();
              if (e.key === "Escape") {
                setAddress("");
                setLabel("");
                setOpen(false);
              }
            }}
            placeholder="wallet address"
            className="w-full rounded-md border border-white/10 bg-portal-navy px-2 py-1.5 font-mono text-2xs text-white placeholder:text-white/25 focus:border-solana-green/60 focus:outline-none"
          />
          <input
            type="text"
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void add();
            }}
            placeholder="label (optional)"
            className="w-full rounded-md border border-white/10 bg-portal-navy px-2 py-1.5 text-2xs text-white placeholder:text-white/25 focus:border-solana-green/60 focus:outline-none"
          />
          <div className="flex items-center gap-2">
            <button
              onClick={() => void add()}
              disabled={busy || address.trim().length === 0}
              className="rounded-md bg-solana-green/90 px-2.5 py-1 text-2xs font-semibold text-portal-navy transition hover:bg-solana-green disabled:opacity-40"
            >
              {busy ? "…" : "Watch"}
            </button>
            <button
              onClick={() => {
                setAddress("");
                setLabel("");
                setOpen(false);
              }}
              className="text-2xs text-white/40 transition hover:text-white/70"
            >
              Cancel
            </button>
          </div>
          <p className="text-2xs leading-relaxed text-white/30">
            First check sets the baseline — later checks only report activity since then.
          </p>
        </div>
      ) : (
        <button
          onClick={() => setOpen(true)}
          className={`w-full rounded-lg border border-dashed border-white/20 px-3 py-2 text-left text-sm text-white/50 transition hover:border-white/40 hover:text-white/80 ${entries.length > 0 ? "mt-1.5" : ""}`}
        >
          Watch an address…
        </button>
      )}
    </div>
  );
}
