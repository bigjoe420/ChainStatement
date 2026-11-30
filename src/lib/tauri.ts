import { invoke } from "@tauri-apps/api/core";

export interface TokenDelta {
  mint: string;
  symbol: string | null;
  amount: number;
}

export interface LedgerEntry {
  timestamp: number;
  slot: number;
  signature: string;
  kind:
    | "TransferIn"
    | "TransferOut"
    | "Swap"
    | "NftSale"
    | "NftPurchase"
    | "Fee"
    | "Unclassified";
  description: string;
  amount_sol: number;
  amount_tokens: TokenDelta[];
  fee_sol: number;
  /** The other side of the movement, when identifiable. */
  counterparty: string | null;
  /**
   * Privacy Rings registration of the counterparty (M4.7): true = ring
   * recipient, false = checked and public, null = unknown (demo/offline).
   */
  ring_registered: boolean | null;
  balance_after_sol: number;
}

export interface Statement {
  address: string;
  period: { year: number; month: number };
  open_balance_sol: number;
  close_balance_sol: number;
  entries: LedgerEntry[];
  open_balance_partial: boolean;
  /** True when the opening balance was anchored to a live on-chain read. */
  open_balance_anchored: boolean;
}

/**
 * A self-contained demo bundle (M3.3): embedded snapshot statements plus
 * header balance and provenance. Rendered exactly like a live statement,
 * but it cost zero network calls — the UI must say so.
 */
export interface DemoBundle {
  label: string;
  network: string;
  address: string;
  balance_sol: number;
  captured_at_unix: number;
  provenance: string;
  statements: Statement[];
}

export function validateAddress(address: string): Promise<boolean> {
  return invoke("validate_address", { address });
}

export function generateStatement(
  address: string,
  before?: number,
  until?: number
): Promise<Statement[]> {
  return invoke("generate_statement", { address, before, until });
}

/**
 * Current point-in-time balance in SOL. The one whitelist exception to
 * "balances are derived from the ledger" — a statement header must show
 * the current balance (owner decision 2026-11-28, see KIMI.md §2.3).
 */
export function getBalance(address: string): Promise<number> {
  return invoke("get_balance", { address });
}

/**
 * Export the viewed statement period to a file (csv | json | html).
 * Returns the absolute file path the backend wrote.
 */
export function exportStatement(statement: Statement, format: string): Promise<string> {
  return invoke("export_statement", { statement, format });
}

/**
 * Per-transaction Proof-of-Payment receipt (M4.6): one click writes a
 * printable HTML receipt AND the verifiable JSON bundle (signature +
 * SHA-256 checksum) side by side. Built from the statement in hand —
 * zero network, works in demo mode.
 */
export interface ReceiptPaths {
  html: string;
  json: string;
  /** True when Privacy Rings evidence (txViewingPk) was attached. */
  shielded: boolean;
}

export function exportReceipt(statement: Statement, signature: string): Promise<ReceiptPaths> {
  return invoke("export_receipt", { statement, signature });
}

/**
 * Demo modes (M3.3): `kind` is "devnet-fixture" | "mainnet-sample".
 * Pure local parse of an embedded snapshot — no provider, no API key,
 * zero metered calls.
 */
export function loadDemo(kind: string): Promise<DemoBundle> {
  return invoke("load_demo", { kind });
}
