import { forwardRef, useState } from "react";

interface Props {
  onLookup: (address: string, fullHistory: boolean) => void;
  busy: boolean;
}

/**
 * The only input the whole product takes. Rendered prominently in the
 * empty state and on demand via the sidebar / top bar. Defaults to a
 * 90-day window: the Enhanced Transactions decode is metered per
 * transaction, so unbounded history on a hot wallet burns real credits
 * (see PROGRESS 2026-11-28). Full history is an explicit opt-in.
 */
const WalletInput = forwardRef<HTMLInputElement, Props>(function WalletInput(
  { onLookup, busy },
  ref
) {
  const [address, setAddress] = useState("");
  const [fullHistory, setFullHistory] = useState(false);

  function submit() {
    if (!busy && address.trim()) onLookup(address.trim(), fullHistory);
  }

  return (
    <div>
      <div className="flex gap-2">
        <input
          ref={ref}
          value={address}
          onChange={(e) => setAddress(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          placeholder="Paste a Solana address — mainnet or devnet"
          spellCheck={false}
          className="w-full rounded-xl border border-portal-rule bg-white px-4 py-3 font-mono text-sm text-portal-ink placeholder:text-portal-mute focus:border-solana-purple focus:outline-none focus:ring-4 focus:ring-solana-purple/10"
        />
        <button
          onClick={submit}
          disabled={busy || !address.trim()}
          className="shrink-0 rounded-xl bg-portal-navy px-5 py-3 text-sm font-semibold text-white transition hover:bg-portal-navyHi disabled:cursor-not-allowed disabled:opacity-50"
        >
          {busy ? "Generating…" : "Generate statement"}
        </button>
      </div>
      <div className="mt-2 flex items-center gap-4">
        <label className="flex cursor-pointer items-center gap-1.5 text-2xs text-portal-sub">
          <input
            type="checkbox"
            checked={fullHistory}
            onChange={(e) => setFullHistory(e.target.checked)}
            className="h-3.5 w-3.5 rounded border-portal-rule accent-solana-purple"
          />
          Full history
          <span className="text-portal-mute">(slow — metered per transaction)</span>
        </label>
        <p className="text-2xs text-portal-mute">
          Default window: last 90 days. Read-only — no keys, no signing.
        </p>
      </div>
    </div>
  );
});

export default WalletInput;
