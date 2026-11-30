use crate::ledger::LedgerEntry;
use serde::Serialize;

use super::Statement;

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("CSV export failed: {0}")]
    Csv(#[from] csv::Error),
    #[error("JSON export failed: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("CSV writer flush failed: {0}")]
    CsvFlush(String),
}

/// CSV row shape — flat, spreadsheet-ready. One row per ledger entry;
/// token deltas are folded into a readable `tokens` column.
#[derive(Debug, Serialize)]
struct CsvRow {
    date: String,
    slot: u64,
    signature: String,
    kind: String,
    description: String,
    counterparty: String,
    amount_sol: f64,
    fee_sol: f64,
    balance_after_sol: f64,
    tokens: String,
}

pub fn to_csv(entries: &[LedgerEntry]) -> Result<String, ExportError> {
    let mut wtr = csv::Writer::from_writer(vec![]);
    for e in entries {
        let dt = chrono::DateTime::<chrono::Utc>::from_timestamp(e.timestamp, 0);
        wtr.serialize(CsvRow {
            date: dt
                .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_else(|| e.timestamp.to_string()),
            slot: e.slot,
            signature: e.signature.clone(),
            kind: format!("{:?}", e.kind),
            description: e.description.clone(),
            counterparty: e.counterparty.clone().unwrap_or_default(),
            amount_sol: e.amount_sol,
            fee_sol: e.fee_sol,
            balance_after_sol: e.balance_after_sol,
            tokens: e
                .amount_tokens
                .iter()
                .map(|t| {
                    format!(
                        "{} {}{}",
                        t.amount,
                        t.symbol.as_deref().unwrap_or(&t.mint),
                        if t.symbol.is_none() { " (mint)" } else { "" }
                    )
                })
                .collect::<Vec<_>>()
                .join("; "),
        })?;
    }
    let inner = wtr.into_inner().map_err(|e| ExportError::CsvFlush(e.to_string()))?;
    Ok(String::from_utf8(inner).unwrap_or_default())
}

/// Schema'd JSON: the full statement object with every receipt field.
pub fn to_json(statement: &Statement) -> Result<String, ExportError> {
    Ok(serde_json::to_string_pretty(statement)?)
}

/// Printable HTML statement — paper-white, monospace ledger columns.
pub fn to_html(statement: &Statement) -> Result<String, ExportError> {
    let mut rows = String::new();
    for e in &statement.entries {
        let dt = chrono::DateTime::<chrono::Utc>::from_timestamp(e.timestamp, 0);
        let date = dt
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| e.timestamp.to_string());
        let debit = if e.amount_sol < 0.0 { format!("{:.9}", -e.amount_sol) } else { String::new() };
        let credit = if e.amount_sol >= 0.0 { format!("{:.9}", e.amount_sol) } else { String::new() };
        rows.push_str(&format!(
            "<tr><td>{date}</td><td>{}</td><td class='num'>{debit}</td><td class='num'>{credit}</td><td class='num'>{:.9}</td><td class='sig'>{}</td></tr>",
            html_escape(&e.description),
            e.balance_after_sol,
            html_escape(&e.signature),
        ));
    }
    Ok(format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>ChainStatement — {} — {:04}-{:02}</title>
<style>
body {{ font-family: 'IBM Plex Mono', monospace; max-width: 900px; margin: 2rem auto; color: #1a2433; }}
h1 {{ font-size: 1.1rem; letter-spacing: .15em; text-transform: uppercase; }}
table {{ width: 100%; border-collapse: collapse; font-size: .8rem; }}
th, td {{ border-bottom: 1px solid #d8dce3; padding: .35rem .5rem; text-align: left; }}
.num {{ text-align: right; font-variant-numeric: tabular-nums; }}
.sig {{ font-size: .65rem; color: #667; }}
.bal {{ display: flex; justify-content: space-between; border-top: 2px solid #0b1b33; padding-top: .5rem; margin-top: 1rem; }}
</style></head><body>
<h1>ChainStatement</h1>
<p>Account: {} &nbsp; Period: {:04}-{:02}</p>
<table><thead><tr><th>Date</th><th>Description</th><th>Debit (SOL)</th><th>Credit (SOL)</th><th>Balance (SOL)</th><th>Receipt</th></tr></thead>
<tbody>{rows}</tbody></table>
<div class="bal"><span>Opening balance: {:.9} SOL{}</span><span>Closing balance: {:.9} SOL</span></div>
</body></html>"#,
        statement.address,
        statement.period.year,
        statement.period.month,
        statement.address,
        statement.period.year,
        statement.period.month,
        statement.open_balance_sol,
        if statement.open_balance_partial { " (partial — ledger starts within period)" } else { "" },
        statement.close_balance_sol,
    ))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
