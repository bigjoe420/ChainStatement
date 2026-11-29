export default function PeriodSelector() {
  return (
    <div className="flex items-center justify-between py-4 font-ledger text-sm">
      <span className="text-ledger-navy">Statement period</span>
      <div className="flex gap-2">
        <button className="rounded-sm border border-ledger-rule px-3 py-1 hover:bg-ledger-rule/40">
          Previous
        </button>
        <span className="px-2 py-1">2026-11</span>
        <button className="rounded-sm border border-ledger-rule px-3 py-1 hover:bg-ledger-rule/40">
          Next
        </button>
      </div>
    </div>
  );
}
