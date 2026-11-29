/** Shared formatting helpers for the statement UI. */

/** SOL with bank-style trimming: up to 6 decimals, trailing zeros cut. */
export function fmtSol(n: number): string {
  const s = n.toFixed(6).replace(/\.?0+$/, "");
  return s === "-0" ? "0" : s;
}

/** Signed SOL for amount columns: explicit + for credits. */
export function fmtSignedSol(n: number): string {
  return n > 0 ? `+${fmtSol(n)}` : fmtSol(n);
}

export function fmtDate(ts: number): string {
  return new Date(ts * 1000).toISOString().slice(0, 10);
}

export function fmtDateLong(ts: number): string {
  return new Date(ts * 1000).toLocaleDateString("en-US", {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

export function fmtPeriod(year: number, month: number): string {
  // Construct with LOCAL components (not Date.UTC): mixing UTC
  // construction with local formatting shifts the month in timezones
  // behind UTC — Nov 1 00:00 UTC renders as "October" in PDT (bug found
  // live 2026-11-28).
  const name = new Date(year, month - 1, 1).toLocaleString("en-US", {
    month: "long",
  });
  return `${name} ${year}`;
}

/** `AY1x…FSNH` — enough to identify, short enough for chips. */
export function truncAddress(a: string): string {
  return a.length > 12 ? `${a.slice(0, 6)}…${a.slice(-4)}` : a;
}

export function truncSig(s: string): string {
  return `${s.slice(0, 8)}…${s.slice(-4)}`;
}
