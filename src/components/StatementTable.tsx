import type { Statement } from "../lib/tauri";

const columns = ["Date", "Description", "Debit", "Credit", "Balance", "Receipt"];

function fmt(ts: number): string {
  return new Date(ts * 1000).toISOString().slice(0, 10);
}

function sol(n: number, signed: boolean): string {
  const v = signed && n > 0 ? `+${n.toFixed(9)}` : n.toFixed(9);
  return v.replace(/\.?0+$/, "");
}

export default function StatementTable({ statements }: { statements: Statement[] }) {
  if (statements.length === 0) {
    return (
      <table className="w-full border-collapse font-ledger text-sm">
        <thead>
          <tr className="border-b-2 border-ledger-navy text-left">
            {columns.map((c) => (
              <th key={c} className="py-2 pr-4 text-xs uppercase tracking-widest text-ledger-navy">
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          <tr>
            <td colSpan={columns.length} className="py-8 text-center text-ledger-rule">
              No statement generated yet — paste an address above.
            </td>
          </tr>
        </tbody>
      </table>
    );
  }

  return (
    <div className="space-y-8">
      {statements.map((s) => (
        <section key={`${s.period.year}-${s.period.month}`}>
          <div className="flex items-baseline justify-between border-b border-ledger-rule pb-1 font-ledger text-sm">
            <h2 className="text-ledger-navy">
              Statement period {s.period.year}-{String(s.period.month).padStart(2, "0")}
            </h2>
            <p className="text-xs text-ledger-rule">
              Open {sol(s.open_balance_sol, false)}
              {s.open_balance_partial ? " (partial — ledger starts within period)" : ""} → Close{" "}
              {sol(s.close_balance_sol, false)} SOL
            </p>
          </div>
          <table className="w-full border-collapse font-ledger text-sm">
            <thead>
              <tr className="border-b-2 border-ledger-navy text-left">
                {columns.map((c) => (
                  <th key={c} className="py-2 pr-4 text-xs uppercase tracking-widest text-ledger-navy">
                    {c}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {s.entries.map((e) => (
                <tr key={e.signature} className="border-b border-ledger-rule/60">
                  <td className="py-1.5 pr-4">{fmt(e.timestamp)}</td>
                  <td className="py-1.5 pr-4">
                    {e.description}
                    {e.amount_tokens.length > 0 && (
                      <span className="ml-2 text-xs text-ledger-rule">
                        {e.amount_tokens
                          .map((t) => `${t.amount} ${t.symbol ?? `${t.mint.slice(0, 4)}…mint`}`)
                          .join("; ")}
                      </span>
                    )}
                  </td>
                  <td className="py-1.5 pr-4 text-right tabular-nums">
                    {e.amount_sol < 0 ? sol(-e.amount_sol, false) : ""}
                  </td>
                  <td className="py-1.5 pr-4 text-right tabular-nums">
                    {e.amount_sol >= 0 ? sol(e.amount_sol, false) : ""}
                  </td>
                  <td className="py-1.5 pr-4 text-right tabular-nums">{sol(e.balance_after_sol, false)}</td>
                  <td className="py-1.5 text-xs text-ledger-rule">{e.signature.slice(0, 12)}…</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      ))}
    </div>
  );
}
