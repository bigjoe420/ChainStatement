export default function WalletInput() {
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
          placeholder="Paste a Solana address (mainnet or devnet)"
          className="w-full rounded-sm border border-ledger-rule bg-white px-3 py-2 font-ledger text-sm"
        />
        <button className="rounded-sm bg-ledger-navy px-4 py-2 font-ledger text-sm text-ledger-paper hover:bg-ledger-navyDeep">
          Generate statement
        </button>
      </div>
      <p className="mt-2 font-ledger text-xs text-ledger-rule">
        Read-only. No keys, no signing — the address is the only input.
      </p>
    </div>
  );
}
