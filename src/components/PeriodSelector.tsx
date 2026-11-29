import type { Statement } from "../lib/tauri";
import { fmtPeriod } from "../lib/format";

interface Props {
  statements: Statement[];
  activeIndex: number;
  onSelect: (index: number) => void;
}

/**
 * Statement-period tabs, one per monthly period in the ledger window.
 * Chronological order; the newest period is selected by default.
 */
export default function PeriodSelector({ statements, activeIndex, onSelect }: Props) {
  if (statements.length === 0) return null;

  return (
    <div className="flex flex-wrap gap-1.5" role="tablist" aria-label="Statement periods">
      {statements.map((s, i) => {
        const active = i === activeIndex;
        return (
          <button
            key={`${s.period.year}-${s.period.month}`}
            role="tab"
            aria-selected={active}
            onClick={() => onSelect(i)}
            className={`rounded-lg px-3.5 py-1.5 text-sm font-medium transition ${
              active
                ? "bg-portal-navy text-white shadow-card"
                : "bg-white text-portal-sub ring-1 ring-portal-rule hover:text-portal-ink hover:ring-portal-mute"
            }`}
          >
            {fmtPeriod(s.period.year, s.period.month)}
            <span className={`tnum ml-2 text-2xs ${active ? "text-white/50" : "text-portal-mute"}`}>
              {s.entries.length} tx
            </span>
          </button>
        );
      })}
    </div>
  );
}
