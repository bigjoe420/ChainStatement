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
  balance_after_sol: number;
}

export interface Statement {
  address: string;
  period: { year: number; month: number };
  open_balance_sol: number;
  close_balance_sol: number;
  entries: LedgerEntry[];
  open_balance_partial: boolean;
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
