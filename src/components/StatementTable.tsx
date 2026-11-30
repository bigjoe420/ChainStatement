import { Fragment, useState } from "react";
import type { DecryptedSlot, LedgerEntry, Statement, ViewingKeyInfo } from "../lib/tauri";
import { decryptTx, exportReceipt } from "../lib/tauri";
import { fmtDate, fmtPeriod, fmtSignedSol, fmtSol, truncAddress, truncSig } from "../lib/format";

const KIND_META: Record<LedgerEntry["kind"], { label: string; chip: string }> = {
  TransferIn: {
    label: "Transfer in",
    chip: "bg-emerald-50 text-emerald-700 ring-emerald-200",
  },
  TransferOut: {
    label: "Transfer out",
    chip: "bg-rose-50 text-rose-700 ring-rose-200",
  },
  Swap: { label: "Swap", chip: "bg-violet-50 text-violet-700 ring-violet-200" },
  NftSale: { label: "NFT sale", chip: "bg-sky-50 text-sky-700 ring-sky-200" },
  NftPurchase: {
    label: "NFT purchase",
    chip: "bg-amber-50 text-amber-700 ring-amber-200",
  },
  Fee: { label: "Fee", chip: "bg-gray-100 text-gray-500 ring-gray-200" },
  Unclassified: {
    label: "Unclassified",
    chip: "bg-amber-50/70 text-amber-800 ring-amber-200",
  },
};

/**
 * M4.7 durable split view. "public" renders the ledger as the public chain
 * sees it (explorer view); "proves" renders each row as a comparison — what
 * the public chain sees vs what your bank receipt proves. The choice
 * survives sessions (localStorage) — "durable" per ROADMAP M4.7.
 */
type ViewMode = "public" | "proves";
const VIEW_KEY = "chainstatement.viewMode";

function initialView(): ViewMode {
  try {
    return localStorage.getItem(VIEW_KEY) === "proves" ? "proves" : "public";
  } catch {
    return "public";
  }
}

function ViewToggle({ view, onSelect }: { view: ViewMode; onSelect: (v: ViewMode) => void }) {
  return (
    <div
      role="tablist"
      aria-label="Statement view"
      className="flex rounded-lg bg-portal-bg p-0.5 ring-1 ring-portal-rule"
    >
      {(
        [
          ["public", "Public chain", "What the public chain sees"],
          ["proves", "Bank receipt", "What your bank receipt proves"],
        ] as const
      ).map(([v, label, title]) => (
        <button
          key={v}
          role="tab"
          aria-selected={view === v}
          title={title}
          onClick={() => onSelect(v)}
          className={`rounded-md px-2.5 py-1 text-2xs font-semibold uppercase tracking-wide transition ${
            view === v
              ? "bg-white text-portal-ink shadow-sm ring-1 ring-portal-rule"
              : "text-portal-mute hover:text-portal-sub"
          }`}
        >
          {label}
        </button>
      ))}
    </div>
  );
}

function SigCopy({ signature }: { signature: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      title={`Signature ${signature} — click to copy`}
      onClick={() => {
        navigator.clipboard.writeText(signature).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        });
      }}
      className="rounded px-1.5 py-0.5 font-mono text-2xs text-portal-mute transition hover:bg-portal-bg hover:text-portal-ink"
    >
      {copied ? "copied ✓" : truncSig(signature)}
    </button>
  );
}

/**
 * Proof-of-Payment receipt (M4.6): one click writes the printable HTML
 * receipt + the verifiable JSON bundle next to each other on disk. The
 * statement row is the base evidence; one lazy Privacy Rings probe per
 * click attaches ring data (txViewingPk) when the index serves it.
 */
function RowReceipt({
  statement,
  entry,
  onError,
}: {
  statement: Statement;
  entry: LedgerEntry;
  onError?: (message: string) => void;
}) {
  const [saved, setSaved] = useState<string | null>(null);
  const [ring, setRing] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <button
      disabled={busy}
      title={`Export a Proof-of-Payment receipt for this transaction (HTML + verifiable JSON)`}
      onClick={async () => {
        setBusy(true);
        try {
          const paths = await exportReceipt(statement, entry.signature);
          setSaved(paths.html);
          setRing(paths.shielded);
        } catch (e) {
          onError?.(String(e));
        } finally {
          setBusy(false);
        }
      }}
      className="rounded-lg bg-white px-2 py-0.5 text-2xs font-semibold uppercase tracking-wide text-portal-sub ring-1 ring-portal-rule transition hover:text-portal-ink hover:ring-portal-mute disabled:opacity-50"
    >
      {saved ? (ring ? "receipt saved ✓ · ring data" : "receipt saved ✓") : busy ? "…" : "receipt"}
    </button>
  );
}

/**
 * M4.5 Shielded Vault decrypt (M4.7 "proves" side). The button lives in
 * the Receipt cell (public view) or the proves cell (split view); the proof
 * panel it opens in public view is a sibling `<tr>` rendered by the table
 * itself (a `<tr>` cannot legally sit inside a `<td>`), so state is
 * hoisted: `proof` = which row is open and its opened slots.
 */
interface ProofState {
  signature: string;
  slots: DecryptedSlot[];
}

function DecryptButton({
  entry,
  vault,
  proof,
  busy,
  onToggle,
}: {
  entry: LedgerEntry;
  vault: ViewingKeyInfo | null;
  proof: ProofState | null;
  busy: boolean;
  onToggle: (signature: string) => void;
}) {
  if (!vault) return null;
  const open = proof?.signature === entry.signature;
  return (
    <button
      disabled={busy}
      title="Open this transaction's shielded slots with the imported viewing key (local decrypt)"
      onClick={() => onToggle(entry.signature)}
      className="rounded-lg bg-violet-50 px-2 py-0.5 text-2xs font-semibold uppercase tracking-wide text-violet-700 ring-1 ring-violet-200 transition hover:ring-violet-400 disabled:opacity-50"
    >
      {busy && !open ? "…" : open ? "hide proof" : proof ? "proof ✓" : "decrypt"}
    </button>
  );
}

/** The expanded "proves" row (public view): what the shielded half of the tx actually says. */
export function ProofCards({ slots }: { slots: DecryptedSlot[] }) {
  return (
    <div className="space-y-2">
      <p className="text-2xs font-semibold uppercase tracking-[0.12em] text-violet-700">
        Shielded proof — opened locally with your viewing key
      </p>
      {slots.map((s) => (
        <div
          key={`${s.event_index}-${s.slot_index}`}
          className="rounded-lg bg-white px-3 py-2 ring-1 ring-violet-100"
        >
          <p className="font-mono text-2xs text-portal-sub">
            slot {s.slot_index} · {s.scheme} · names{" "}
            <span title={s.view_tag}>{truncAddress(s.view_tag)}</span>
            {s.registration_checked &&
              (s.registration_match ? (
                <span className="ml-1.5 font-semibold text-emerald-600">· registration match ✓</span>
              ) : (
                <span className="ml-1.5 font-semibold text-amber-600">· key not registered here</span>
              ))}
          </p>
          <p className="mt-0.5 font-mono text-2xs text-portal-ink">
            asset {s.asset_id ?? "?"} · amount {s.amount ?? "?"}
            {s.trailing_len > 0 && <> · +{s.trailing_len} bytes (blinding/program)</>}
            {s.integrity &&
              (s.integrity.status === "verified" ? (
                <span className="ml-1.5 font-semibold text-emerald-700" title={s.integrity.detail}>
                  · utxo_hash verified ✓
                </span>
              ) : s.integrity.status === "mismatch" ? (
                <span className="ml-1.5 font-semibold text-red-600" title={s.integrity.detail}>
                  · utxo_hash MISMATCH ✗
                </span>
              ) : (
                <span className="ml-1.5 text-portal-mute" title={s.integrity.detail}>
                  · integrity skipped
                </span>
              ))}
          </p>
          <p
            className="mt-0.5 max-w-full truncate font-mono text-2xs text-portal-mute"
            title={s.plaintext_hex}
          >
            0x{s.plaintext_hex}
          </p>
        </div>
      ))}
      <p className="text-2xs leading-relaxed text-portal-mute">
        AES-CTR output is unauthenticated — trust comes from two on-chain anchors: the registration
        match (this key is the one the chain registered for this slot's owner) and the utxo_hash
        recompute (the opened plaintext hashes to the proof-verified on-chain commitment).
      </p>
    </div>
  );
}

function ProofRow({ slots }: { slots: DecryptedSlot[] }) {
  return (
    <tr>
      <td colSpan={5} className="bg-violet-50/40 px-6 py-3">
        <ProofCards slots={slots} />
      </td>
    </tr>
  );
}

/** Compact per-slot proof line for the split view's "receipt proves" cell. */
function CompactProof({ slots }: { slots: DecryptedSlot[] }) {
  return (
    <div className="space-y-0.5">
      {slots.map((s) => (
        <p key={`${s.event_index}-${s.slot_index}`} className="font-mono text-2xs text-portal-ink">
          slot {s.slot_index} · asset {s.asset_id ?? "?"} · amount {s.amount ?? "?"}
          {s.registration_match && (
            <span className="ml-1.5 text-emerald-600" title="viewing key matches the on-chain registration">
              · registered ✓
            </span>
          )}
          {s.integrity &&
            (s.integrity.status === "verified" ? (
              <span className="ml-1.5 font-semibold text-emerald-700" title={s.integrity.detail}>
                · utxo_hash ✓
              </span>
            ) : s.integrity.status === "mismatch" ? (
              <span className="ml-1.5 font-semibold text-red-600" title={s.integrity.detail}>
                · utxo_hash ✗
              </span>
            ) : (
              <span className="ml-1.5 text-portal-mute" title={s.integrity.detail}>
                · integrity skipped
              </span>
            ))}
        </p>
      ))}
    </div>
  );
}

/** Privacy Rings routing badge (shared by both views). */
function RingBadge({ entry }: { entry: LedgerEntry }) {
  if (entry.ring_registered === true) {
    return (
      <span
        title={`Counterparty ${entry.counterparty ?? ""} is registered with Privacy Rings — this payment can route through a shielded ring`}
        className="ml-1.5 inline-block rounded-md bg-violet-50 px-1.5 py-0.5 align-middle text-2xs font-semibold text-violet-700 ring-1 ring-violet-200"
      >
        shielded ring
      </span>
    );
  }
  if (entry.ring_registered === false) {
    return (
      <span
        title="Counterparty checked against Privacy Rings registration — not registered, standard public transfer"
        className="ml-1.5 inline-block rounded-md bg-gray-50 px-1.5 py-0.5 align-middle text-2xs font-medium text-gray-400 ring-1 ring-gray-200"
      >
        public
      </span>
    );
  }
  return null;
}

/**
 * The statement paper: one monthly period as a bank ledger table.
 * Every row is receipt-linked (signature = the on-chain evidence).
 *
 * M4.7 durable split view: "public" = the ledger as the public chain sees it;
 * "proves" = per-row comparison — what the public chain sees vs what your
 * bank receipt proves (decrypted amounts + integrity verdicts where a
 * viewing key has opened them, explicit decrypt otherwise — metered index
 * reads stay deliberate, never automatic).
 */
export default function StatementTable({
  statement,
  vault,
  onError,
}: {
  statement: Statement | null;
  vault: ViewingKeyInfo | null;
  onError?: (message: string) => void;
}) {
  const [proof, setProof] = useState<ProofState | null>(null);
  const [busySig, setBusySig] = useState<string | null>(null);
  const [view, setView] = useState<ViewMode>(initialView);

  const selectView = (v: ViewMode) => {
    setView(v);
    try {
      localStorage.setItem(VIEW_KEY, v);
    } catch {
      // persistence is best-effort; the view still works for this session
    }
  };

  const toggleProof = async (signature: string) => {
    if (proof?.signature === signature) {
      setProof(null);
      return;
    }
    setBusySig(signature);
    try {
      const slots = await decryptTx(signature);
      setProof({ signature, slots });
    } catch (e) {
      onError?.(String(e));
    } finally {
      setBusySig(null);
    }
  };

  if (!statement) {
    return (
      <div className="rounded-2xl bg-portal-card px-6 py-16 text-center shadow-card">
        <p className="text-sm font-medium text-portal-sub">No statement generated yet</p>
        <p className="mt-1 text-2xs text-portal-mute">
          Paste a Solana address above to build a bank-grade ledger from on-chain receipts.
        </p>
      </div>
    );
  }

  const { period, entries, open_balance_partial } = statement;
  const proves = view === "proves";

  return (
    <section className="overflow-hidden rounded-2xl bg-portal-card shadow-card">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-portal-rule px-6 pt-5 pb-4">
        <h2 className="text-[15px] font-semibold tracking-tight">
          {fmtPeriod(period.year, period.month)}
        </h2>
        <div className="flex flex-wrap items-center gap-3">
          <ViewToggle view={view} onSelect={selectView} />
          <p className="text-2xs text-portal-mute">
            {entries.length} transaction{entries.length === 1 ? "" : "s"}
            {open_balance_partial && (
              <span className="ml-1.5 text-amber-600">
                · window starts mid-period — open balance is a partial ledger read
              </span>
            )}
            {statement.open_balance_anchored && (
              <span
                title="Opening balance derived from an on-chain balance read at fetch time"
                className="ml-1.5 text-sky-600"
              >
                · open balance anchored to on-chain balance
              </span>
            )}
          </p>
        </div>
      </header>

      <table className="w-full border-collapse text-sm">
        <thead>
          <tr className="border-b border-portal-rule text-left">
            {(proves
              ? ["Date", "What the public chain sees", "What your bank receipt proves", "Balance", "Receipt"]
              : ["Date", "Description", "Amount", "Balance", "Receipt"]
            ).map((c) => (
              <th
                key={c}
                className="px-6 py-2.5 text-2xs font-semibold uppercase tracking-[0.12em] text-portal-mute first:pl-6"
              >
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {entries.map((e) => (
            <Fragment key={e.signature}>
              <tr className="border-b border-portal-rule/60 transition-colors last:border-0 hover:bg-portal-bg/60">
                <td className="tnum whitespace-nowrap px-6 py-3 font-mono text-2xs text-portal-sub">
                  {fmtDate(e.timestamp)}
                </td>
                {proves ? (
                  <>
                    <td className="max-w-[360px] px-6 py-3">
                      <span
                        className={`mr-2 inline-block rounded-md px-1.5 py-0.5 align-middle text-2xs font-medium ring-1 ${KIND_META[e.kind].chip}`}
                      >
                        {KIND_META[e.kind].label}
                      </span>
                      <span className="text-portal-ink">{e.description}</span>
                      <RingBadge entry={e} />
                      <span className="tnum ml-2 font-mono text-2xs text-portal-sub">
                        {fmtSignedSol(e.amount_sol)} SOL
                      </span>
                      {e.amount_tokens.length > 0 && (
                        <span className="mt-0.5 block text-2xs text-portal-mute">
                          {e.amount_tokens
                            .map((t) => `${t.amount} ${t.symbol ?? `${t.mint.slice(0, 4)}…`}`)
                            .join(" · ")}
                        </span>
                      )}
                    </td>
                    <td className="max-w-[360px] px-6 py-3">
                      {e.ring_registered === true ? (
                        proof?.signature === e.signature ? (
                          <CompactProof slots={proof.slots} />
                        ) : vault ? (
                          <DecryptButton
                            entry={e}
                            vault={vault}
                            proof={proof}
                            busy={busySig === e.signature}
                            onToggle={(sig) => void toggleProof(sig)}
                          />
                        ) : (
                          <span className="text-2xs text-portal-mute">
                            shielded — import a viewing key (sidebar) to prove the amounts
                          </span>
                        )
                      ) : (
                        <span className="text-2xs text-portal-mute">
                          public — the receipt certifies the signature, amount and running balance
                          (SHA-256 bundle)
                          {e.ring_registered === null && " · ring registration unchecked (demo/offline)"}
                        </span>
                      )}
                    </td>
                  </>
                ) : (
                  <>
                    <td className="max-w-[380px] px-6 py-3">
                      <span
                        className={`mr-2 inline-block rounded-md px-1.5 py-0.5 align-middle text-2xs font-medium ring-1 ${KIND_META[e.kind].chip}`}
                      >
                        {KIND_META[e.kind].label}
                      </span>
                      <span className="text-portal-ink">{e.description}</span>
                      <RingBadge entry={e} />
                      {e.amount_tokens.length > 0 && (
                        <span className="mt-0.5 block text-2xs text-portal-mute">
                          {e.amount_tokens
                            .map((t) => `${t.amount} ${t.symbol ?? `${t.mint.slice(0, 4)}…`}`)
                            .join(" · ")}
                        </span>
                      )}
                    </td>
                    <td
                      className={`tnum whitespace-nowrap px-6 py-3 text-right font-medium ${
                        e.amount_sol > 0
                          ? "text-emerald-600"
                          : e.amount_sol < 0
                            ? "text-portal-ink"
                            : "text-portal-mute"
                      }`}
                    >
                      {fmtSignedSol(e.amount_sol)}
                      <span className="ml-1 text-2xs font-normal text-portal-mute">SOL</span>
                    </td>
                  </>
                )}
                <td className="tnum whitespace-nowrap px-6 py-3 text-right text-portal-sub">
                  {fmtSol(e.balance_after_sol)}
                </td>
                <td className="px-6 py-3 text-right">
                  <span className="inline-flex items-center gap-1.5">
                    <SigCopy signature={e.signature} />
                    <RowReceipt statement={statement} entry={e} onError={onError} />
                    {!proves && (
                      <DecryptButton
                        entry={e}
                        vault={vault}
                        proof={proof}
                        busy={busySig === e.signature}
                        onToggle={(sig) => void toggleProof(sig)}
                      />
                    )}
                  </span>
                </td>
              </tr>
              {!proves && proof?.signature === e.signature && <ProofRow slots={proof.slots} />}
            </Fragment>
          ))}
        </tbody>
      </table>
    </section>
  );
}
