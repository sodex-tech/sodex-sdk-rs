use clap::ValueEnum;
use serde::Deserialize;
use serde_json::{Value, json};
use sodex_sdk::{
    Error,
    trading::types::{OrderBook, Symbol},
};
use std::{
    fmt::Write as _,
    io::{self, Write as _},
    process::ExitCode,
};

mod market;

use market::{book_table, markets_table};

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Format {
    Table,
    Json,
    Jsonl,
}

pub(super) enum TableView {
    Markets,
    Book,
    Data,
}

pub(super) fn print_result(
    result: sodex_sdk::Result<Value>,
    format: Format,
    view: TableView,
) -> ExitCode {
    let mut stdout = io::stdout().lock();
    let (written, exit_code) = match result {
        Ok(data) => {
            let written = if matches!(format, Format::Table) {
                stdout.write_all(table_text(&data, view).as_bytes())
            } else {
                writeln!(stdout, "{}", json!({"ok": true, "data": data}))
            };
            let exit_code = if data.get("items").is_some()
                && matches!(
                    data["status"].as_str(),
                    Some("partial" | "rejected" | "unknown")
                ) {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            };
            (written, exit_code)
        }
        Err(error) => {
            let written = match format {
                Format::Json => writeln!(stdout, "{}", json!({"ok": false, "error": error})),
                Format::Jsonl => writeln!(stdout, "{}", json!({"type":"error","error":error})),
                Format::Table => Ok(()),
            };
            let mut stderr = io::stderr().lock();
            let _ = if matches!(format, Format::Table) {
                writeln!(stderr, "{}", error_text(&error))
            } else {
                writeln!(stderr, "{error}")
            };
            (written, ExitCode::FAILURE)
        }
    };
    match written {
        Ok(()) => exit_code,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => exit_code,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "cannot write to stdout: {error}");
            ExitCode::FAILURE
        }
    }
}

fn error_text(error: &Error) -> String {
    let mut message = error.to_string();
    if let Some(reference) = &error.reference {
        write!(message, "\nReference: {reference}").unwrap();
    }
    if let Some(data) = &error.revert_data {
        write!(message, "\nRevert data: {data}").unwrap();
    }
    if let Some(seconds) = error.retry_after_seconds {
        write!(message, "\nRetry after: {seconds} s").unwrap();
    }
    message
}

fn table_text(value: &Value, view: TableView) -> String {
    match view {
        TableView::Markets => {
            if let Ok(markets) = Vec::<Symbol>::deserialize(value) {
                return markets_table(&markets);
            }
        }
        TableView::Book => {
            if let Some(symbol) = value.get("symbol").and_then(Value::as_str)
                && let Some(book) = value.get("book")
                && let Ok(book) = OrderBook::deserialize(book)
            {
                return book_table(symbol, book);
            }
        }
        TableView::Data => {}
    }

    format!(
        "{}\n",
        serde_json::to_string_pretty(value).expect("JSON value is serializable")
    )
}

#[cfg(test)]
#[test]
fn markets_show_order_limits_and_other_responses_keep_their_fields() {
    let markets = json!([{
        "id": 1, "name": "BTC-USD", "displayName": "BTC/USD", "baseCoin": "BTC",
        "quoteCoin": "vUSDC", "status": "TRADING", "tickSize": "0.1", "stepSize": "0.00001",
        "minPrice": "0.1", "maxPrice": "0", "minQuantity": "0.00001", "maxQuantity": "20",
        "marketMinQuantity": "0.00002", "marketMaxQuantity": "10",
        "minNotional": "5", "maxNotional": "1000000"
    }]);
    let output = table_text(&markets, TableView::Markets);
    assert!(output.contains("ID 1 · base BTC · quote vUSDC"));
    assert!(output.contains("Price: min 0.1, max unbounded, tick 0.1"));
    assert!(output.contains("Quantity: min 0.00001, max 20, step 0.00001"));
    assert!(output.contains("Market quantity: min 0.00002, max 10"));
    assert!(output.contains("Notional: min 5, max 1000000"));

    let funds = json!([{"displayName":"Example","vault":"0x1234","details":{"available":true}}]);
    assert_eq!(
        serde_json::from_str::<Value>(&table_text(&funds, TableView::Data)).unwrap(),
        funds
    );
}

#[cfg(test)]
#[test]
fn default_error_includes_the_submission_reference() {
    let error = Error::new(
        sodex_sdk::ErrorKind::SubmissionUnknown,
        "submission status is unknown",
    )
    .with_reference("recover-order-42");
    assert_eq!(
        error_text(&error),
        "submission status is unknown\nReference: recover-order-42"
    );
}
