import { useState } from "react";
import { clearViewingKey, decryptTx, importViewingKey, type DecryptedSlot, type ViewingKeyInfo } from "../lib/tauri";
import { ProofCards } from "./StatementTable";

interface Props {
  /** Imported key info (public half only), or null when the vault is empty. */
  vault: ViewingKeyInfo | null;
  onVaultChange: (info: ViewingKeyInfo | null) => void;
  onError: (message: string) => void;
}

/**
 * M4.5 Shielded Vault — viewing-key import. The panel sells the posture
 * before it sells the feature: decryption-only, session-only, never
 * leaves this app. The secret is typed into a password field and handed
 * straight to the backend; only the derived PUBLIC key comes back.
 *
 * With a key imported, a standalone "open by signature" box also lives
 * here: shielded transfers are invisible on the public ledger by design,
 * so a recipient's statement may have no row to decrypt from — an
 * auditor always knows the transaction signature.
 */
export default function ViewingKeyPanel({ vault, onVaultChange, onError }: Props) {
  const [open, setOpen] = useState(false);
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  const [sig, setSig] = useState("");
  const [decrypting, setDecrypting] = useState(false);
  const [opened, setOpened] = useState<DecryptedSlot[] | null>(null);

  const importKey = async () => {
    if (!secret.trim()) return;
    setBusy(true);
    try {
      const info = await importViewingKey(secret.trim());
      onVaultChange(info);
      setSecret("");
      setOpen(false);
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const forget = async () => {
    try {
      await clearViewingKey();
    } finally {
      setSecret("");
      setSig("");
      setOpened(null);
      onVaultChange(null);
    }
  };

  const openBySignature = async () => {
    if (!sig.trim()) return;
    setDecrypting(true);
    try {
      setOpened(await decryptTx(sig.trim()));
    } catch (e) {
      onError?.(String(e));
    } finally {
      setDecrypting(false);
    }
  };

  return (
    <div className="px-3">
      <p className="px-2 pb-1.5 text-2xs font-semibold uppercase tracking-[0.14em] text-white/35">
        Shielded Vault
      </p>

      {vault ? (
        <div className="rounded-lg bg-portal-navyHi px-3 py-2.5 ring-1 ring-white/10">
          <span className="flex items-center justify-between">
            <span className="flex items-center gap-1.5 text-sm font-medium">
              <span className="h-1.5 w-1.5 rounded-full bg-solana-green" />
              Key imported
            </span>
            <button
              onClick={forget}
              title="Remove the key from memory immediately (it is never stored on disk)"
              className="text-2xs font-semibold uppercase tracking-wide text-white/40 transition hover:text-white/80"
            >
              Forget
            </button>
          </span>
          <span
            className="mt-1 block font-mono text-2xs text-white/45"
            title={`viewing pubkey (base64): ${vault.viewing_pubkey_b64}`}
          >
            fp {vault.fingerprint}…
          </span>
          <span className="mt-1 block text-2xs leading-relaxed text-white/30">
            Session-only — cleared on restart. Compare the full pubkey (hover) with your wallet
            export before trusting a decrypt.
          </span>
          {/* Standalone decrypt: shielded transfers leave no public-ledger
              row, so the signature is the natural entry point. */}
          <div className="mt-2 space-y-1.5">
            <input
              type="text"
              value={sig}
              onChange={(e) => setSig(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void openBySignature();
              }}
              placeholder="tx signature — open shielded slots"
              className="w-full rounded-md border border-white/10 bg-portal-navy px-2 py-1.5 font-mono text-2xs text-white placeholder:text-white/25 focus:border-violet-400/60 focus:outline-none"
            />
            <button
              onClick={() => void openBySignature()}
              disabled={decrypting || sig.trim().length === 0}
              className="rounded-md bg-violet-500/80 px-2.5 py-1 text-2xs font-semibold text-white transition hover:bg-violet-500 disabled:opacity-40"
            >
              {decrypting ? "Opening…" : "Decrypt"}
            </button>
            {opened && (
              <div className="rounded-md bg-white p-2">
                <ProofCards slots={opened} />
              </div>
            )}
          </div>
        </div>
      ) : open ? (
        <div className="space-y-2 rounded-lg bg-portal-navyHi px-3 py-2.5 ring-1 ring-white/10">
          <input
            type="password"
            autoFocus
            value={secret}
            onChange={(e) => setSecret(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void importKey();
              if (e.key === "Escape") {
                setSecret("");
                setOpen(false);
              }
            }}
            placeholder="Viewing key (64 hex chars)"
            className="w-full rounded-md border border-white/10 bg-portal-navy px-2 py-1.5 font-mono text-2xs text-white placeholder:text-white/25 focus:border-solana-green/60 focus:outline-none"
          />
          <div className="flex items-center gap-2">
            <button
              onClick={() => void importKey()}
              disabled={busy || secret.trim().length === 0}
              className="rounded-md bg-solana-green/90 px-2.5 py-1 text-2xs font-semibold text-portal-navy transition hover:bg-solana-green disabled:opacity-40"
            >
              {busy ? "…" : "Import"}
            </button>
            <button
              onClick={() => {
                setSecret("");
                setOpen(false);
              }}
              className="text-2xs text-white/40 transition hover:text-white/70"
            >
              Cancel
            </button>
          </div>
          <p className="text-2xs leading-relaxed text-white/30">
            Decryption-only — this key cannot sign or spend, and this app never signs. The secret
            stays in memory only.
          </p>
        </div>
      ) : (
        <button
          onClick={() => setOpen(true)}
          className="w-full rounded-lg border border-dashed border-white/20 px-3 py-2.5 text-left text-sm text-white/50 transition hover:border-white/40 hover:text-white/80"
        >
          Import viewing key…
        </button>
      )}
    </div>
  );
}
