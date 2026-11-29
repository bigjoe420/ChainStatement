import { useState } from "react";
import type { Statement } from "../lib/tauri";
import { exportStatement } from "../lib/tauri";

interface Props {
  statement: Statement | null;
  onError: (message: string) => void;
}

const FORMATS = ["csv", "json", "html"] as const;

/**
 * Export actions for the viewed period. The backend writes the file to
 * Documents/ChainStatement/ and returns the path — no save dialog, no
 * metered recompute (the statement is already in hand).
 */
export default function ExportBar({ statement, onError }: Props) {
  const [saved, setSaved] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function exportFmt(fmt: (typeof FORMATS)[number]) {
    if (!statement || busy) return;
    setBusy(true);
    setSaved(null);
    onError("");
    try {
      const path = await exportStatement(statement, fmt);
      setSaved(path);
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      <p className="text-2xs text-portal-mute">
        Exports reuse the same ledger — every row stays receipt-linked.
        {saved && (
          <span className="ml-2 inline-flex items-center gap-1.5 text-emerald-700">
            Saved
            <code className="rounded bg-emerald-50 px-1.5 py-0.5 font-mono text-2xs">{saved}</code>
            <CopyPath path={saved} />
          </span>
        )}
      </p>
      <div className="flex items-center gap-2">
        <span className="mr-1 text-2xs font-semibold uppercase tracking-[0.12em] text-portal-mute">
          Export
        </span>
        {FORMATS.map((fmt) => (
          <button
            key={fmt}
            onClick={() => exportFmt(fmt)}
            disabled={!statement || busy}
            title={statement ? `Export this period as ${fmt.toUpperCase()}` : "Generate a statement first"}
            className="rounded-lg bg-white px-3.5 py-1.5 text-sm font-medium uppercase text-portal-sub ring-1 ring-portal-rule transition hover:text-portal-ink hover:ring-portal-mute disabled:cursor-not-allowed disabled:opacity-50"
          >
            {fmt}
          </button>
        ))}
      </div>
    </div>
  );
}

function CopyPath({ path }: { path: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      onClick={() => {
        navigator.clipboard.writeText(path).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        });
      }}
      className="rounded px-1.5 py-0.5 text-2xs font-medium text-portal-mute transition hover:bg-portal-bg hover:text-portal-ink"
    >
      {copied ? "Copied" : "Copy path"}
    </button>
  );
}
