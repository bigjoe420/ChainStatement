import { useState } from "react";
import { validateAddress, generateStatement, type Statement } from "../lib/tauri";

interface Props {
  onResult: (statements: Statement[]) => void;
  onError: (message: string) => void;
}

export default function WalletInput({ onResult, onError }: Props) {
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit() {
    onError("");
    try {
      await validateAddress(address);
    } catch (e) {
      onError(String(e));
      return;
    }
    setBusy(true);
    try {
      // Unbounded fetch for now; the period selector will pass a window
      // once M3.1 lands.
      onResult(await generateStatement(address.trim()));
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="border-b border-ledger-rule pb-4">
      <label
        htmlFor="wallet"
        className="font-ledger text-xs uppercase tracking-widest text-ledger-navy"
      >
        Wallet address
      </label>
      <div className="mt-2 flex gap-2">
        <input
          id="wallet"
          value={address}
          onChange={(e) => setAddress(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && !busy && submit()}
          placeholder="Paste a Solana address (mainnet or devnet)"
          className="w-full rounded-sm border border-ledger-rule bg-white px-3 py-2 font-ledger text-sm"
        />
        <button
          onClick={submit}
          disabled={busy}
          className="rounded-sm bg-ledger-navy px-4 py-2 font-ledger text-sm text-ledger-paper hover:bg-ledger-navyDeep disabled:opacity-50"
        >
          {busy ? "Fetching…" : "Generate statement"}
        </button>
      </div>
      <p className="mt-2 font-ledger text-xs text-ledger-rule">
        Read-only. No keys, no signing — the address is the only input.
      </p>
    </div>
  );
}
