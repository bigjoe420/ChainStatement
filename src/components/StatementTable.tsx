import { useState } from "react";
import type { LedgerEntry, Statement } from "../lib/tauri";
import { exportReceipt } from "../lib/tauri";
import { fmtDate, fmtPeriod, fmtSignedSol, fmtSol, truncSig } from "../lib/format";

const KIND_META: Record<LedgerEntry["kind"], { label: string; chip: string }> = {
  TransferIn: {
    label: "Transfer in",
    chip: "bg-emerald-50 text-emerald-700 ring-emerald-200",
  },
  TransferOut: {
    label: "Transfer out",
    chip: "bg-rose-50 text-rose-700 ring-rose-200",
  },
  Swap: { label: "Swap", chip: "bg-violet-50 text-violet-700 ring-violet-200" },
  NftSale: { label: "NFT sale", chip: "bg-sky-50 text-sky-700 ring-sky-200" },
  NftPurchase: {
    label: "NFT purchase",
    chip: "bg-amber-50 text-amber-700 ring-amber-200",
  },
  Fee: { label: "Fee", chip: "bg-gray-100 text-gray-500 ring-gray-200" },
  Unclassified: {
    label: "Unclassified",
    chip: "bg-amber-50/70 text-amber-800 ring-amber-200",
  },
};

function SigCopy({ signature }: { signature: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      title={`Signature ${signature} — click to copy`}
      onClick={() => {
        navigator.clipboard.writeText(signature).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        });
      }}
      className="rounded px-1.5 py-0.5 font-mono text-2xs text-portal-mute transition hover:bg-portal-bg hover:text-portal-ink"
    >
      {copied ? "copied ✓" : truncSig(signature)}
    </button>
  );
}

/**
 * Proof-of-Payment receipt (M4.6): one click writes the printable HTML
 * receipt + the verifiable JSON bundle next to each other on disk. The
 * statement row is the base evidence; one lazy Privacy Rings probe per
 * click attaches ring data (txViewingPk) when the index serves it.
 */
function RowReceipt({
  statement,
  entry,
  onError,
}: {
  statement: Statement;
  entry: LedgerEntry;
  onError?: (message: string) => void;
}) {
  const [saved, setSaved] = useState<string | null>(null);
  const [ring, setRing] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <button
      disabled={busy}
      title={`Export a Proof-of-Payment receipt for this transaction (HTML + verifiable JSON)`}
      onClick={async () => {
        setBusy(true);
        try {
          const paths = await exportReceipt(statement, entry.signature);
          setSaved(paths.html);
          setRing(paths.shielded);
        } catch (e) {
          onError?.(String(e));
        } finally {
          setBusy(false);
        }
      }}
      className="rounded-lg bg-white px-2 py-0.5 text-2xs font-semibold uppercase tracking-wide text-portal-sub ring-1 ring-portal-rule transition hover:text-portal-ink hover:ring-portal-mute disabled:opacity-50"
    >
      {saved ? (ring ? "receipt saved ✓ · ring data" : "receipt saved ✓") : busy ? "…" : "receipt"}
    </button>
  );
}

/**
 * The statement paper: one monthly period as a bank ledger table.
 * Every row is receipt-linked (signature = the on-chain evidence).
 */
export default function StatementTable({
  statement,
  onError,
}: {
  statement: Statement | null;
  onError?: (message: string) => void;
}) {
  if (!statement) {
    return (
      <div className="rounded-2xl bg-portal-card px-6 py-16 text-center shadow-card">
        <p className="text-sm font-medium text-portal-sub">No statement generated yet</p>
        <p className="mt-1 text-2xs text-portal-mute">
          Paste a Solana address above to build a bank-grade ledger from on-chain receipts.
        </p>
      </div>
    );
  }

  const { period, entries, open_balance_partial } = statement;

  return (
    <section className="overflow-hidden rounded-2xl bg-portal-card shadow-card">
      <header className="flex flex-wrap items-baseline justify-between gap-2 border-b border-portal-rule px-6 pt-5 pb-4">
        <h2 className="text-[15px] font-semibold tracking-tight">
          {fmtPeriod(period.year, period.month)}
        </h2>
        <p className="text-2xs text-portal-mute">
          {entries.length} transaction{entries.length === 1 ? "" : "s"}
          {open_balance_partial && (
            <span className="ml-1.5 text-amber-600">
              · window starts mid-period — open balance is a partial ledger read
            </span>
          )}
          {statement.open_balance_anchored && (
            <span
              title="Opening balance derived from an on-chain balance read at fetch time"
              className="ml-1.5 text-sky-600"
            >
              · open balance anchored to on-chain balance
            </span>
          )}
        </p>
      </header>

      <table className="w-full border-collapse text-sm">
        <thead>
          <tr className="border-b border-portal-rule text-left">
            {["Date", "Description", "Amount", "Balance", "Receipt"].map((c) => (
              <th
                key={c}
                className="px-6 py-2.5 text-2xs font-semibold uppercase tracking-[0.12em] text-portal-mute first:pl-6"
              >
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {entries.map((e) => (
            <tr
              key={e.signature}
              className="border-b border-portal-rule/60 transition-colors last:border-0 hover:bg-portal-bg/60"
            >
              <td className="tnum whitespace-nowrap px-6 py-3 font-mono text-2xs text-portal-sub">
                {fmtDate(e.timestamp)}
              </td>
              <td className="max-w-[380px] px-6 py-3">
                <span
                  className={`mr-2 inline-block rounded-md px-1.5 py-0.5 align-middle text-2xs font-medium ring-1 ${KIND_META[e.kind].chip}`}
                >
                  {KIND_META[e.kind].label}
                </span>
                <span className="text-portal-ink">{e.description}</span>
                {e.ring_registered === true && (
                  <span
                    title={`Counterparty ${e.counterparty ?? ""} is registered with Privacy Rings — this payment can route through a shielded ring`}
                    className="ml-1.5 inline-block rounded-md bg-violet-50 px-1.5 py-0.5 align-middle text-2xs font-semibold text-violet-700 ring-1 ring-violet-200"
                  >
                    shielded ring
                  </span>
                )}
                {e.ring_registered === false && (
                  <span
                    title="Counterparty checked against Privacy Rings registration — not registered, standard public transfer"
                    className="ml-1.5 inline-block rounded-md bg-gray-50 px-1.5 py-0.5 align-middle text-2xs font-medium text-gray-400 ring-1 ring-gray-200"
                  >
                    public
                  </span>
                )}
                {e.amount_tokens.length > 0 && (
                  <span className="mt-0.5 block text-2xs text-portal-mute">
                    {e.amount_tokens
                      .map((t) => `${t.amount} ${t.symbol ?? `${t.mint.slice(0, 4)}…`}`)
                      .join(" · ")}
                  </span>
                )}
              </td>
              <td
                className={`tnum whitespace-nowrap px-6 py-3 text-right font-medium ${
                  e.amount_sol > 0
                    ? "text-emerald-600"
                    : e.amount_sol < 0
                      ? "text-portal-ink"
                      : "text-portal-mute"
                }`}
              >
                {fmtSignedSol(e.amount_sol)}
                <span className="ml-1 text-2xs font-normal text-portal-mute">SOL</span>
              </td>
              <td className="tnum whitespace-nowrap px-6 py-3 text-right text-portal-sub">
                {fmtSol(e.balance_after_sol)}
              </td>
              <td className="px-6 py-3 text-right">
                <span className="inline-flex items-center gap-1.5">
                  <SigCopy signature={e.signature} />
                  <RowReceipt statement={statement} entry={e} onError={onError} />
                </span>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
