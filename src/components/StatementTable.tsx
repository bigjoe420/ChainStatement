const columns = ["Date", "Description", "Debit", "Credit", "Balance", "Receipt"];

export default function StatementTable() {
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
