import { useState } from "react";
import WalletInput from "./components/WalletInput";
import StatementTable from "./components/StatementTable";
import PeriodSelector from "./components/PeriodSelector";
import ExportBar from "./components/ExportBar";
import type { Statement } from "./lib/tauri";

export default function App() {
  const [statements, setStatements] = useState<Statement[]>([]);
  const [error, setError] = useState("");

  return (
    <div className="min-h-screen bg-ledger-navyDeep p-8">
      <header className="mx-auto max-w-5xl">
        <h1 className="font-ledger text-2xl tracking-wide text-ledger-paper">
          ChainStatement
        </h1>
        <p className="mt-1 font-ledger text-sm text-ledger-rule">
          Any Solana wallet address in. A bank-grade statement out.
        </p>
      </header>
      <main className="mx-auto mt-8 max-w-5xl rounded-sm bg-ledger-paper p-6 shadow-xl">
        <WalletInput onResult={setStatements} onError={setError} />
        {error && (
          <p className="mt-3 font-ledger text-sm text-red-700">{error}</p>
        )}
        <PeriodSelector />
        <StatementTable statements={statements} />
        <ExportBar />
      </main>
    </div>
  );
}
