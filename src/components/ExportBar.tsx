/**
 * Export actions. Backend CSV/JSON/HTML builders exist; IPC wiring lands
 * in M3.2. Until then the buttons render disabled with an honest label —
 * no fake controls.
 */
export default function ExportBar() {
  return (
    <div className="flex items-center justify-between">
      <p className="text-2xs text-portal-mute">
        Exports reuse the same ledger — every row stays receipt-linked.
      </p>
      <div className="flex items-center gap-2">
        <span className="mr-1 text-2xs font-semibold uppercase tracking-[0.12em] text-portal-mute">
          Export
        </span>
        {["CSV", "JSON", "HTML"].map((fmt) => (
          <button
            key={fmt}
            disabled
            title="Export wiring ships in M3.2"
            className="cursor-not-allowed rounded-lg bg-white px-3.5 py-1.5 text-sm font-medium text-portal-mute ring-1 ring-portal-rule"
          >
            {fmt}
          </button>
        ))}
      </div>
    </div>
  );
}
