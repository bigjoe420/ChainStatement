export default function ExportBar() {
  return (
    <div className="mt-6 flex items-center justify-end gap-2 border-t border-ledger-rule pt-4">
      <span className="mr-auto font-ledger text-xs uppercase tracking-widest text-ledger-rule">
        Export
      </span>
      {["CSV", "JSON", "HTML"].map((fmt) => (
        <button
          key={fmt}
          className="rounded-sm border border-ledger-navy px-3 py-1 font-ledger text-sm text-ledger-navy hover:bg-ledger-navy hover:text-ledger-paper"
        >
          {fmt}
        </button>
      ))}
    </div>
  );
}
