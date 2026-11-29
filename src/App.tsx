import WalletInput from "./components/WalletInput";
import StatementTable from "./components/StatementTable";
import PeriodSelector from "./components/PeriodSelector";
import ExportBar from "./components/ExportBar";

export default function App() {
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
        <WalletInput />
        <PeriodSelector />
        <StatementTable />
        <ExportBar />
      </main>
    </div>
  );
}
