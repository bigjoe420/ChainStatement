import { useState } from "react";
import type { Statement } from "../lib/tauri";
import { fmtPeriod, fmtSol, truncAddress } from "../lib/format";

interface Props {
  address: string;
  /** Current point-in-time balance in SOL; null while loading. */
  balance: number | null;
  /** The currently selected statement period, if any. */
  period: Statement | null;
  /**
   * When set (demo modes), the balance is a committed snapshot, not a
   * live read — the label must say so. Value is the capture date.
   */
  snapshotDate?: string | null;
}

function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      onClick={() => {
        navigator.clipboard.writeText(text).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        });
      }}
      className="rounded px-1.5 py-0.5 text-2xs font-medium text-portal-mute transition hover:bg-portal-bg hover:text-portal-ink"
    >
      {copied ? "Copied" : "Copy"}
    </button>
  );
}

/**
 * Account-summary card — the bank-portal header. Current balance is a
 * live getBalance read (point-in-time, owner-approved); period open/close
 * stay ledger-derived.
 */
export default function AccountSummary({ address, balance, period, snapshotDate }: Props) {
  const activity = period
    ? {
        count: period.entries.length,
        open: period.open_balance_sol,
        close: period.close_balance_sol,
        partial: period.open_balance_partial,
        anchored: period.open_balance_anchored,
      }
    : null;

  return (
    <section className="relative overflow-hidden rounded-2xl bg-portal-navy text-white shadow-lift">
      {/* Solana gradient accent line — brand colors, per solana.com/branding */}
      <div className="solana-gradient h-1 w-full" />

      <div className="flex flex-wrap items-end justify-between gap-6 px-6 py-6">
        <div>
          <div className="flex items-center gap-2">
            <h2 className="text-2xs font-semibold uppercase tracking-[0.16em] text-white/50">
              Public Checking · Solana
            </h2>
            <span className="rounded-full bg-white/10 px-2 py-0.5 text-2xs font-medium text-white/70">
              {truncAddress(address)}
            </span>
            <CopyButton text={address} />
          </div>

          <p className="mt-1 text-sm text-white/45">
            {period ? fmtPeriod(period.period.year, period.period.month) : "Statement"}
          </p>

          <p className="tnum mt-3 text-[44px] font-semibold leading-none tracking-tight">
            {balance === null ? (
              <span className="inline-block h-9 w-40 animate-pulse rounded-lg bg-white/10 align-middle" />
            ) : (
              <>
                {fmtSol(balance)}
                <span className="ml-2 text-xl font-medium text-white/45">SOL</span>
              </>
            )}
          </p>
          <p className="mt-2 text-2xs font-medium uppercase tracking-[0.14em] text-white/35">
            {snapshotDate
              ? `Snapshot balance · ${snapshotDate}`
              : "Current balance · live read"}
          </p>
        </div>

        <div className="flex gap-8">
          <div>
            <p className="text-2xs font-semibold uppercase tracking-[0.14em] text-white/40">
              Period open
            </p>
            <p className="tnum mt-1.5 text-lg font-semibold">
              {activity ? fmtSol(activity.open) : "—"}
              {activity?.partial && (
                <span className="ml-1.5 align-middle text-2xs font-medium text-amber-300">
                  partial
                </span>
              )}
              {activity?.anchored && (
                <span
                  title="Opening balance derived from an on-chain balance read at fetch time"
                  className="ml-1.5 align-middle text-2xs font-medium text-sky-300"
                >
                  anchored
                </span>
              )}
            </p>
          </div>
          <div>
            <p className="text-2xs font-semibold uppercase tracking-[0.14em] text-white/40">
              Period close
            </p>
            <p className="tnum mt-1.5 text-lg font-semibold">
              {activity ? fmtSol(activity.close) : "—"}
            </p>
          </div>
          <div>
            <p className="text-2xs font-semibold uppercase tracking-[0.14em] text-white/40">
              Transactions
            </p>
            <p className="tnum mt-1.5 text-lg font-semibold">
              {activity ? activity.count : "—"}
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
