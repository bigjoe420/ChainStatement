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
