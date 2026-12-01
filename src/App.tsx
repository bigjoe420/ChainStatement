import { useCallback, useEffect, useRef, useState } from "react";
import Sidebar from "./components/Sidebar";
import WalletInput from "./components/WalletInput";
import AccountSummary from "./components/AccountSummary";
import PeriodSelector from "./components/PeriodSelector";
import StatementTable from "./components/StatementTable";
import ExportBar from "./components/ExportBar";
import DiffPanel from "./components/DiffPanel";
import { generateStatement, getBalance, getNetworkInfo, loadDemo, validateAddress, type DemoBundle, type Statement, type ViewingKeyInfo } from "./lib/tauri";
import logomark from "./assets/brand/solana-logomark.svg";

export default function App() {
  const [address, setAddress] = useState<string | null>(null);
  const [statements, setStatements] = useState<Statement[]>([]);
  const [activeIndex, setActiveIndex] = useState(0);
  const [balance, setBalance] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [demo, setDemo] = useState<DemoBundle | null>(null);
  const [vault, setVault] = useState<ViewingKeyInfo | null>(null);
  const [network, setNetwork] = useState<string>("Mainnet-beta");
  const inputRef = useRef<HTMLInputElement>(null);

  // Cluster identity comes from the backend config (CHAIN_RPC_BASE can
  // point the same build at devnet) — fetched once on mount, silent on
  // failure since the pill has a sane default.
  useEffect(() => {
    getNetworkInfo()
      .then((n) => setNetwork(n.label))
      .catch(() => {});
  }, []);

  const lookup = useCallback(async (addr: string, fullHistory: boolean) => {
    setError("");
    setDemo(null);
    try {
      await validateAddress(addr);
    } catch (e) {
      setError(String(e));
      inputRef.current?.focus();
      return;
    }

    setBusy(true);
    setAddress(addr);
    setBalance(null);
    // The balance is a fast point-in-time read — surface it the moment it
    // lands, even while the full history pagination is still running.
    getBalance(addr)
      .then(setBalance)
      .catch((e) => console.warn("getBalance failed:", e));

    try {
      // Burn guard: default to the last 90 days. Decode is metered per
      // transaction — an unbounded hot-wallet history (15k+ txs) is real
      // money. Full history stays available as an explicit opt-in.
      const until = fullHistory ? undefined : Math.floor(Date.now() / 1000) - 90 * 86_400;
      const stmts = await generateStatement(addr, undefined, until);
      setStatements(stmts);
      setActiveIndex(Math.max(0, stmts.length - 1)); // newest period
    } catch (e) {
      setStatements([]);
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }, []);

  const focusLookup = useCallback(() => inputRef.current?.focus(), []);

  // Demo modes (M3.3): an embedded snapshot — instant, zero network, works
  // without an API key. The demo stays visibly labeled the whole session.
  const openDemo = useCallback(async (kind: string) => {
    setError("");
    setBusy(true);
    try {
      const bundle = await loadDemo(kind);
      setAddress(bundle.address);
      setStatements(bundle.statements);
      setActiveIndex(Math.max(0, bundle.statements.length - 1));
      setBalance(bundle.balance_sol);
      setDemo(bundle);
    } catch (e) {
      setDemo(null);
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }, []);

  return (
    <div className="flex h-screen overflow-hidden">
      <Sidebar account={address} onNewLookup={focusLookup} vault={vault} onVaultChange={setVault} onWatchLookup={(addr) => void lookup(addr, false)} onError={setError} network={network} />

      <main className="flex-1 overflow-y-auto">
        {!address ? (
          /* Empty state — the lookup is the product's front door. */
          <div className="flex min-h-full items-center justify-center px-8">
            <div className="w-full max-w-xl">
              <img src={logomark} alt="Solana logomark" className="h-12 w-14" />
              <h1 className="mt-6 text-4xl font-semibold tracking-tight text-portal-ink">
                Any Solana wallet in.
                <br />
                A bank-grade statement out.
              </h1>
              <p className="mt-3 max-w-md text-sm leading-relaxed text-portal-sub">
                Plain-English ledger, running balances, monthly periods — every
                row receipt-linked to the chain it came from.
              </p>
              <div className="mt-8">
                <WalletInput ref={inputRef} onLookup={lookup} busy={busy} />
                {error && (
                  <p className="mt-3 text-sm font-medium text-rose-600">{error}</p>
                )}
              </div>
              <div className="mt-6 flex items-center gap-3">
                <span className="text-2xs text-portal-mute">No wallet handy? Open a demo:</span>
                <button
                  onClick={() => openDemo("devnet-fixture")}
                  disabled={busy}
                  className="rounded-lg bg-white px-3 py-1.5 text-2xs font-semibold text-portal-sub ring-1 ring-portal-rule transition hover:text-portal-ink hover:ring-portal-mute disabled:opacity-50"
                >
                  Devnet fixture
                </button>
                <button
                  onClick={() => openDemo("mainnet-sample")}
                  disabled={busy}
                  className="rounded-lg bg-white px-3 py-1.5 text-2xs font-semibold text-portal-sub ring-1 ring-portal-rule transition hover:text-portal-ink hover:ring-portal-mute disabled:opacity-50"
                >
                  Mainnet sample
                </button>
              </div>
            </div>
          </div>
        ) : (
          <div className="mx-auto max-w-6xl space-y-5 px-8 py-6">
            {/* Top bar */}
            <div className="flex items-center justify-between">
              <div>
                <h1 className="text-xl font-semibold tracking-tight">Statement</h1>
                <p className="font-mono text-2xs text-portal-mute">{address}</p>
              </div>
              <div className="flex items-center gap-2">
                <span className="rounded-full bg-white px-3 py-1 text-2xs font-semibold uppercase tracking-[0.1em] text-portal-sub ring-1 ring-portal-rule">
                  {demo?.network ?? network}
                </span>
                <span className="rounded-full bg-emerald-50 px-3 py-1 text-2xs font-semibold uppercase tracking-[0.1em] text-emerald-700 ring-1 ring-emerald-200">
                  Read-only
                </span>
                {demo && (
                  <span className="rounded-full bg-amber-50 px-3 py-1 text-2xs font-semibold uppercase tracking-[0.1em] text-amber-700 ring-1 ring-amber-200">
                    Demo
                  </span>
                )}
              </div>
            </div>

            {demo && (
              <p className="text-2xs leading-relaxed text-amber-700">
                {demo.label} · snapshot {new Date(demo.captured_at_unix * 1000).toLocaleDateString()}. {demo.provenance}
              </p>
            )}

            {error && (
              <div className="rounded-xl bg-rose-50 px-4 py-2.5 text-sm font-medium text-rose-700 ring-1 ring-rose-200">
                {error}
              </div>
            )}

            <AccountSummary
              address={address}
              balance={balance}
              period={statements[activeIndex] ?? null}
              snapshotDate={
                demo ? new Date(demo.captured_at_unix * 1000).toLocaleDateString() : null
              }
            />
            <PeriodSelector
              statements={statements}
              activeIndex={activeIndex}
              onSelect={setActiveIndex}
            />
            <StatementTable statement={statements[activeIndex] ?? null} vault={vault} onError={setError} />
            <ExportBar statement={statements[activeIndex] ?? null} onError={setError} />
            <DiffPanel statements={statements} onError={setError} />

            <div className="pt-2">
              <WalletInput ref={inputRef} onLookup={lookup} busy={busy} />
              {busy && (
                <p className="mt-2 text-2xs text-portal-mute">
                  Fetching on-chain history — balance lands first, the ledger
                  follows.
                </p>
              )}
            </div>
          </div>
        )}
      </main>
    </div>
  );
}
