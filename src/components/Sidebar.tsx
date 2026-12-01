import logomark from "../assets/brand/solana-logomark.svg";
import { truncAddress } from "../lib/format";
import ViewingKeyPanel from "./ViewingKeyPanel";
import WatchlistPanel from "./WatchlistPanel";
import type { ViewingKeyInfo } from "../lib/tauri";

interface Props {
  /** Current account being viewed, if any. */
  account: string | null;
  /** Focus the lookup input (sidebar "New lookup" action). */
  onNewLookup: () => void;
  /** M4.5 Shielded Vault state — the import panel lives here. */
  vault: ViewingKeyInfo | null;
  onVaultChange: (info: ViewingKeyInfo | null) => void;
  /** M4.2 — load a watched address as the main statement view. */
  onWatchLookup: (address: string) => void;
  onError: (message: string) => void;
  /** Cluster label from backend config (Mainnet-beta | Devnet | …). */
  network: string;
}

/**
 * Bank-portal navigation rail. The app has one real surface today
 * (the statement), so the nav holds the account context plus live
 * network status — no dead menu items.
 */
export default function Sidebar({ account, onNewLookup, vault, onVaultChange, onWatchLookup, onError, network }: Props) {
  return (
    <aside className="flex w-60 shrink-0 flex-col bg-portal-navy text-white">
      {/* Product identity */}
      <div className="flex items-center gap-2.5 px-5 pt-6 pb-5">
        <img src={logomark} alt="Solana logomark" className="h-7 w-8" />
        <div className="leading-tight">
          <p className="text-[15px] font-semibold tracking-tight">ChainStatement</p>
          <p className="text-2xs font-medium uppercase tracking-[0.14em] text-white/40">
            Bank-grade ledgers
          </p>
        </div>
      </div>

      {/* Account context */}
      <div className="px-3">
        <p className="px-2 pb-1.5 text-2xs font-semibold uppercase tracking-[0.14em] text-white/35">
          Account
        </p>
        {account ? (
          <button
            onClick={onNewLookup}
            className="group w-full rounded-lg bg-portal-navyHi px-3 py-2.5 text-left ring-1 ring-white/10 transition hover:ring-white/25"
          >
            <span className="flex items-center justify-between">
              <span className="text-sm font-medium">Public Checking</span>
              <span className="h-1.5 w-1.5 rounded-full bg-solana-green" />
            </span>
            <span className="mt-0.5 block font-mono text-2xs text-white/45 group-hover:text-white/70">
              {truncAddress(account)}
            </span>
          </button>
        ) : (
          <button
            onClick={onNewLookup}
            className="w-full rounded-lg border border-dashed border-white/20 px-3 py-2.5 text-left text-sm text-white/50 transition hover:border-white/40 hover:text-white/80"
          >
            Look up a wallet…
          </button>
        )}
      </div>

      {/* Shielded Vault — viewing-key import (M4.5) */}
      <div className="mt-4">
        <ViewingKeyPanel vault={vault} onVaultChange={onVaultChange} onError={onError} />
      </div>

      {/* Watchlist — saved addresses re-checked on demand (M4.2) */}
      <div className="mt-4">
        <WatchlistPanel onLookup={onWatchLookup} onError={onError} />
      </div>

      {/* Status block */}
      <div className="mt-auto space-y-3 px-5 pb-6">
        <div className="rounded-lg bg-portal-navyHi/60 px-3 py-2.5 ring-1 ring-white/5">
          <p className="flex items-center gap-1.5 text-2xs font-semibold uppercase tracking-[0.14em] text-white/40">
            <span className="h-1.5 w-1.5 rounded-full bg-solana-green" />
            {network}
          </p>
          <p className="mt-1 text-2xs leading-relaxed text-white/35">
            Read-only · no keys, no signing. The address is the only input.
          </p>
        </div>
        <p className="px-1 text-2xs text-white/25">v0.1.0 · read-only</p>
      </div>
    </aside>
  );
}
