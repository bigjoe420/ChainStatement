import { useState } from "react";
import type { ChangedRow, DiffRow, Statement, StatementDiff } from "../lib/tauri";
import { diffPeriods } from "../lib/tauri";
import { fmtDate, fmtPeriod, fmtSignedSol, truncSig } from "../lib/format";

/**
 * M4.1 — statement diff between two periods. Reconciliation the way a bank
 * customer asks for it: "what does period B say that period A didn't?"
 * Rows are keyed by signature (the receipt anchor); the backend separates
 * new activity, vanished rows, and same-signature drift field by field.
 */
export default function DiffPanel({
  statements,
  onError,
}: {
  statements: Statement[];
  onError?: (message: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [leftIdx, setLeftIdx] = useState(Math.max(0, statements.length - 2));
  const [rightIdx, setRightIdx] = useState(Math.max(0, statements.length - 1));
  const [diff, setDiff] = useState<StatementDiff | null>(null);
  const [busy, setBusy] = useState(false);

  if (statements.length < 2) return null;

  const left = statements[Math.min(leftIdx, statements.length - 1)];
  const right = statements[Math.min(rightIdx, statements.length - 1)];

  const run = async () => {
    setBusy(true);
    try {
      setDiff(await diffPeriods(left, right));
    } catch (e) {
      onError?.(String(e));
    } finally {
      setBusy(false);
    }
  };

  const periodSelect = (value: number, onChange: (i: number) => void) => (
    <select
      value={Math.min(value, statements.length - 1)}
      onChange={(e) => onChange(Number(e.target.value))}
      className="rounded-lg bg-white px-2 py-1 font-mono text-2xs text-portal-ink ring-1 ring-portal-rule"
    >
      {statements.map((s, i) => (
        <option key={`${s.period.year}-${s.period.month}`} value={i}>
          {fmtPeriod(s.period.year, s.period.month)} ({s.entries.length} tx)
        </option>
      ))}
    </select>
  );

  return (
    <section className="rounded-2xl bg-portal-card shadow-card">
      <button
        onClick={() => setOpen(!open)}
        className="flex w-full items-center justify-between px-6 py-3.5 text-left"
      >
        <span className="text-sm font-semibold tracking-tight">Compare periods</span>
        <span className="text-2xs font-medium uppercase tracking-wide text-portal-mute">
          {open ? "close ▴" : "open ▾"}
        </span>
      </button>

      {open && (
        <div className="border-t border-portal-rule px-6 py-4">
          <div className="flex flex-wrap items-center gap-2">
            {periodSelect(leftIdx, setLeftIdx)}
            <span className="text-2xs font-medium text-portal-mute">→</span>
            {periodSelect(rightIdx, setRightIdx)}
            <button
              onClick={() => void run()}
              disabled={busy}
              className="rounded-lg bg-portal-navy px-3 py-1 text-2xs font-semibold uppercase tracking-wide text-white transition hover:opacity-90 disabled:opacity-50"
            >
              {busy ? "…" : "diff"}
            </button>
          </div>

          {diff && (
            <div className="mt-4 space-y-4">
              <p className="font-mono text-2xs text-portal-sub">
                {fmtPeriod(diff.left.year, diff.left.month)} → {fmtPeriod(diff.right.year, diff.right.month)}
                <span className="ml-2 text-emerald-700">+{diff.added.length} new</span>
                {diff.removed.length > 0 && (
                  <span className="ml-2 text-rose-600">−{diff.removed.length} gone</span>
                )}
                {diff.changed.length > 0 && (
                  <span className="ml-2 text-amber-700">±{diff.changed.length} changed</span>
                )}
                <span className="ml-2 text-portal-mute">{diff.unchanged} unchanged</span>
                <span className="ml-2 text-portal-ink">
                  · close Δ {fmtSignedSol(diff.balance_delta_sol)} SOL
                </span>
              </p>

              {diff.added.length === 0 &&
                diff.removed.length === 0 &&
                diff.changed.length === 0 && (
                  <p className="text-2xs text-portal-mute">
                    The two periods agree on every shared receipt — nothing new, nothing gone,
                    nothing reclassified.
                  </p>
                )}

              {diff.added.length > 0 && (
                <DiffSection
                  title="New in the later period"
                  tone="emerald"
                  rows={diff.added.map((r) => ({ key: r.signature, row: r }))}
                  render={(r: DiffRow) => (
                    <>
                      {fmtDate(r.timestamp)} · {r.description} ·{" "}
                      <span className="tnum">{fmtSignedSol(r.amount_sol)} SOL</span>
                      <span className="ml-1.5 text-portal-mute" title={r.signature}>
                        {truncSig(r.signature)}
                      </span>
                    </>
                  )}
                />
              )}

              {diff.removed.length > 0 && (
                <DiffSection
                  title="Only in the earlier period"
                  tone="rose"
                  rows={diff.removed.map((r) => ({ key: r.signature, row: r }))}
                  render={(r: DiffRow) => (
                    <>
                      {fmtDate(r.timestamp)} · {r.description} ·{" "}
                      <span className="tnum">{fmtSignedSol(r.amount_sol)} SOL</span>
                      <span className="ml-1.5 text-portal-mute" title={r.signature}>
                        {truncSig(r.signature)}
                      </span>
                    </>
                  )}
                />
              )}

              {diff.changed.length > 0 && (
                <div>
                  <p className="text-2xs font-semibold uppercase tracking-[0.12em] text-amber-700">
                    Reclassified between generations
                  </p>
                  <ul className="mt-1.5 space-y-1.5">
                    {diff.changed.map((c: ChangedRow) => (
                      <li key={c.signature} className="font-mono text-2xs text-portal-ink">
                        <span title={c.signature}>{truncSig(c.signature)}</span>
                        <span className="ml-1.5 text-portal-mute">{c.description}</span>
                        <ul className="ml-4 mt-0.5 space-y-0.5 text-portal-sub">
                          {c.changes.map((f) => (
                            <li key={f.field}>
                              <span className="text-portal-mute">{f.field}:</span> {f.left} → {f.right}
                            </li>
                          ))}
                        </ul>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function DiffSection<T>({
  title,
  tone,
  rows,
  render,
}: {
  title: string;
  tone: "emerald" | "rose";
  rows: { key: string; row: T }[];
  render: (row: T) => React.ReactNode;
}) {
  const color = tone === "emerald" ? "text-emerald-700" : "text-rose-600";
  return (
    <div>
      <p className={`text-2xs font-semibold uppercase tracking-[0.12em] ${color}`}>{title}</p>
      <ul className="mt-1.5 space-y-1">
        {rows.map(({ key, row }) => (
          <li key={key} className="font-mono text-2xs text-portal-ink">
            {render(row)}
          </li>
        ))}
      </ul>
    </div>
  );
}
