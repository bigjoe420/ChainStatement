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
 * M4.1 — reconciliation between two periods of the same wallet (see
 * `diff_periods`). `added`/`removed` are signature-keyed set differences;
 * `changed` lists same-signature rows whose content drifted, field by field.
 */
export interface DiffRow {
  signature: string;
  timestamp: number;
  kind: string;
  description: string;
  amount_sol: number;
  counterparty: string | null;
  ring_registered: boolean | null;
  balance_after_sol: number;
}

export interface FieldChange {
  field: string;
  left: string;
  right: string;
}

export interface ChangedRow {
  signature: string;
  timestamp: number;
  description: string;
  changes: FieldChange[];
}

export interface StatementDiff {
  left: { year: number; month: number };
  right: { year: number; month: number };
  added: DiffRow[];
  removed: DiffRow[];
  changed: ChangedRow[];
  unchanged: number;
  left_close_balance_sol: number;
  right_close_balance_sol: number;
  balance_delta_sol: number;
}

/** Reconcile two generated statement periods of the same wallet (pure, local). */
export function diffPeriods(left: Statement, right: Statement): Promise<StatementDiff> {
  return invoke("diff_periods", { left, right });
}

/**
 * M4.2 — watchlist. Saved addresses re-checked on demand; a check pages the
 * signatures-only mode of the history endpoint for activity since the last
 * check, so it is cheap by construction. Stored locally (app-data dir).
 */
export interface WatchedAddress {
  address: string;
  label: string | null;
  added_at_unix: number;
  last_check_unix: number | null;
  last_new_count: number;
  last_check_status: string;
}

export interface WatchCheckResult {
  address: string;
  new_count: number;
  /** True when the call only established the baseline (first check). */
  baseline: boolean;
  checked_at_unix: number;
  newest_signature: string | null;
  newest_block_time: number | null;
}

export function watchList(): Promise<WatchedAddress[]> {
  return invoke("watch_list");
}

export function watchAdd(address: string, label?: string | null): Promise<WatchedAddress[]> {
  return invoke("watch_add", { address, label: label ?? null });
}

export function watchRemove(address: string): Promise<WatchedAddress[]> {
  return invoke("watch_remove", { address });
}

export function watchCheck(address: string): Promise<WatchCheckResult> {
  return invoke("watch_check", { address });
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

/** Cluster identity for the network pill — works without an API key. */
export interface NetworkInfo {
  label: string;
  rpc_base: string;
  has_api_key: boolean;
}

export function getNetworkInfo(): Promise<NetworkInfo> {
  return invoke("get_network_info");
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

/**
 * M4.5 Shielded Vault — the read-only promise, kept precisely: the imported
 * secret is the DECRYPTION-ONLY viewing key. It cannot sign, it cannot
 * derive nullifier secrets, and it lives only in this session's backend
 * memory — cleared on restart, never written to disk.
 */
export interface ViewingKeyInfo {
  /** base64 of the derived viewing pubkey — verify against your wallet's export. */
  viewing_pubkey_b64: string;
  /** First 4 pubkey bytes as hex — compact display handle. */
  fingerprint: string;
}

export function importViewingKey(secretHex: string): Promise<ViewingKeyInfo> {
  return invoke("import_viewing_key", { secretHex });
}

export function clearViewingKey(): Promise<void> {
  return invoke("clear_viewing_key");
}

/**
 * M4.5 phase 2 — utxo_hash integrity recompute result. `verified`: the opened
 * plaintext is the one the chain committed to. `mismatch`: wrong key or
 * corrupt ciphertext. `skipped`: an input was unavailable (stated in detail).
 */
export interface SlotIntegrity {
  status: "verified" | "mismatch" | "skipped";
  detail: string;
}

/**
 * One shielded output slot opened locally — the M4.7 "proves" content.
 * `registration_match` anchors the KEY (AES-CTR output is unauthenticated);
 * `integrity` anchors the PLAINTEXT (Poseidon utxo_hash vs the on-chain
 * commitment) — together they make the opened plaintext trustworthy.
 */
export interface DecryptedSlot {
  tx_signature: string;
  event_index: number;
  slot_index: number;
  /** Owner the slot names (indexer view tag). */
  view_tag: string;
  scheme: string;
  registration_checked: boolean;
  registration_match: boolean;
  asset_id: number | null;
  amount: number | null;
  trailing_len: number;
  plaintext_hex: string;
  integrity: SlotIntegrity | null;
}

/**
 * Decrypt the shielded slots of one transaction with the imported viewing
 * key. `slotIndex` omitted → open every slot the key is registered for.
 */
export function decryptTx(
  signature: string,
  slotIndex?: number | null
): Promise<DecryptedSlot[]> {
  return invoke("decrypt_tx", { signature, slotIndex: slotIndex ?? null });
}
