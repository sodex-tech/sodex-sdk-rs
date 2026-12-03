use crate::trading::{
    actions::kind::ActionKind,
    signing::{OrderReference, PreparedAction},
};
use crate::{Error, ErrorKind, Result};

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Serialize)]
pub struct Submission {
    pub status: &'static str,
    pub reference: String,
    pub data: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<BatchItem>,
}

#[derive(Debug, Serialize)]
pub struct BatchItem {
    pub reference: String,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
}

pub(super) fn decode_submission(
    action: &PreparedAction,
    mut envelope: Value,
) -> Result<Submission> {
    let reference = action.reference();
    let unknown =
        |message| Error::new(ErrorKind::SubmissionUnknown, message).with_reference(reference);
    check_code(&envelope, reference)?;
    let data = envelope
        .get_mut("data")
        .map(Value::take)
        .unwrap_or(Value::Null);
    let mut items = Vec::new();
    match action.kind() {
        ActionKind::NewOrder
        | ActionKind::BatchNewOrder
        | ActionKind::CancelOrder
        | ActionKind::BatchCancelOrder
        | ActionKind::ReplaceOrder => {
            if let Some(references) = action.batch() {
                let entries = data
                    .as_array()
                    .ok_or_else(|| unknown("batch result is not an array"))?;
                if matches!(action.kind(), ActionKind::CancelOrder)
                    && references.len() == 1
                    && let [entry] = entries.as_slice()
                    && entry["code"].as_i64() == Some(0)
                {
                    check_order_item(entry, &references[0], action, 0)?;
                }
                items = batch_items(references, entries, action);
            } else if matches!(action.kind(), ActionKind::ReplaceOrder) {
                return Err(unknown("missing replacement order references"));
            } else {
                let item = data
                    .as_array()
                    .filter(|items| items.len() == 1)
                    .and_then(|items| items.first())
                    .ok_or_else(|| unknown("gateway did not return a single order result"))?;
                if !matches!(action.kind(), ActionKind::CancelOrder) {
                    let expected = if matches!(action.kind(), ActionKind::BatchCancelOrder) {
                        action.spot_cancel_id()
                    } else {
                        Some(reference)
                    };
                    let omitted_failed_cancel_id = action.spot_cancel_id().is_some()
                        && item.get("clOrdID").is_none()
                        && item["code"].as_i64().is_some_and(|code| code != 0);
                    if !omitted_failed_cancel_id && item["clOrdID"].as_str() != expected {
                        return Err(unknown("gateway did not echo the client request ID"));
                    }
                }
                check_order_item(item, reference, action, 0)?;
            }
        }
        ActionKind::NewDcaOrder => {
            check_code(&data, reference)?;
            strategy_id(&data, reference, None)?;
        }
        ActionKind::CancelDcaOrder(id) => {
            check_code(&data, reference)?;
            strategy_id(&data, reference, Some(*id))?;
        }
        ActionKind::NewTwapOrder => strategy_id(&data, reference, None)?,
        ActionKind::CancelTwapOrder(id) => strategy_id(&data, reference, Some(*id))?,
        ActionKind::TransferAsset => {
            let returned_id = data["id"]
                .as_u64()
                .or_else(|| data["id"].as_str().and_then(|id| id.parse().ok()))
                .ok_or_else(|| unknown("gateway did not return a transfer ID"))?;
            if returned_id != 0 && returned_id.to_string() != reference {
                return Err(unknown("gateway returned a different transfer ID"));
            }
        }
        ActionKind::ModifyOrder(target) => {
            // A response may omit the payload or include an item code.
            if !data.is_null() {
                if conflicts_with_target(&data, target) {
                    return Err(unknown("gateway returned a different modification target"));
                }
                check_code(&data, reference)?;
            }
        }
        ActionKind::RevokeApiKey
        | ActionKind::ScheduleCancel
        | ActionKind::UpdateLeverage
        | ActionKind::UpdateCollateral
        | ActionKind::UpdateMargin => {}
    }
    let status = if items.is_empty() || items.iter().all(|item| item.status == "accepted") {
        "submitted"
    } else if items.iter().all(|item| item.status == "rejected") {
        "rejected"
    } else if items.iter().all(|item| item.status == "unknown") {
        "unknown"
    } else {
        "partial"
    };
    let reference = match action.kind() {
        ActionKind::NewDcaOrder | ActionKind::NewTwapOrder => data["orderID"].to_string(),
        _ => reference.to_owned(),
    };
    Ok(Submission {
        status,
        reference,
        data,
        items,
    })
}

fn strategy_id(data: &Value, reference: &str, expected: Option<u64>) -> Result<()> {
    let id = data["orderID"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(|| {
            Error::new(
                ErrorKind::SubmissionUnknown,
                "gateway did not return a positive strategy order ID",
            )
            .with_reference(reference)
        })?;
    if expected.is_some_and(|expected| expected != id) {
        return Err(Error::new(
            ErrorKind::SubmissionUnknown,
            "gateway returned a different strategy order ID",
        )
        .with_reference(reference));
    }
    Ok(())
}

fn batch_items(
    references: &[String],
    entries: &[Value],
    action: &PreparedAction,
) -> Vec<BatchItem> {
    let perps_cancels = matches!(action.kind(), ActionKind::CancelOrder)
        .then(|| match_perps_cancels(action, references.len(), entries));
    references
        .iter()
        .enumerate()
        .map(|(index, reference)| {
            let entry = if let Some(matched) = &perps_cancels {
                matched[index]
            } else {
                let mut matches = entries
                    .iter()
                    .filter(|entry| entry["clOrdID"].as_str() == Some(reference));
                matches.next().filter(|_| matches.next().is_none())
            };
            let result = entry.map_or_else(
                || {
                    Err(Error::new(
                        ErrorKind::SubmissionUnknown,
                        "gateway result cannot be matched to this item",
                    )
                    .with_reference(reference))
                },
                |entry| check_order_item(entry, reference, action, index),
            );
            let status = match &result {
                Ok(()) => "accepted",
                Err(error) if error.kind == ErrorKind::BusinessRejected => "rejected",
                Err(_) => "unknown",
            };
            BatchItem {
                reference: reference.clone(),
                status,
                data: entry.cloned(),
                error: result.err(),
            }
        })
        .collect()
}

fn match_perps_cancels<'a>(
    action: &PreparedAction,
    target_count: usize,
    entries: &'a [Value],
) -> Vec<Option<&'a Value>> {
    // A row can echo both ID kinds, possibly pointing at two different signed targets.
    let mut matches = vec![Vec::new(); target_count];
    let mut ordered = entries.len() == target_count;
    for (row, entry) in entries.iter().enumerate() {
        let targets: Vec<_> = (0..target_count)
            .filter(|&i| matches_cancel_target(entry, action.perps_cancel_target(i)))
            .collect();
        for &i in &targets {
            ordered &= i == row;
            matches[i].push((targets.len() == 1).then_some(entry));
        }
    }
    matches
        .into_iter()
        .enumerate()
        .map(|(i, matched)| match matched.as_slice() {
            [entry] => *entry,
            // Omitted IDs are attributable by position only while the response agrees with that order.
            [] if ordered => Some(&entries[i]),
            _ => None,
        })
        .collect()
}

fn check_order_item(
    entry: &Value,
    reference: &str,
    action: &PreparedAction,
    index: usize,
) -> Result<()> {
    if action
        .perps_cancel_target(index)
        .is_some_and(|target| conflicts_with_target(entry, target))
    {
        return Err(Error::new(
            ErrorKind::SubmissionUnknown,
            "gateway returned a different cancellation target",
        )
        .with_reference(reference));
    }
    if let Some((order_id, original)) = action.spot_cancel_target(index) {
        // An echoed target must agree with the signed request.
        let wrong_id = order_id
            .zip(entry.get("orderID"))
            .is_some_and(|(id, v)| v.as_u64() != Some(id));
        let wrong_client = original
            .zip(entry.get("origClOrdID"))
            .is_some_and(|(id, v)| v.as_str() != Some(id));
        if wrong_id || wrong_client {
            return Err(Error::new(
                ErrorKind::SubmissionUnknown,
                "gateway returned a different Spot cancellation target",
            )
            .with_reference(reference));
        }
    }
    check_code(entry, reference)
}

fn conflicts_with_target(entry: &Value, target: &OrderReference) -> bool {
    match target {
        OrderReference::Id(id) => entry
            .get("orderID")
            .is_some_and(|v| v.as_u64() != Some(*id)),
        OrderReference::ClientId(id) => {
            entry.get("clOrdID").is_some_and(|v| v.as_str() != Some(id))
        }
    }
}

fn matches_cancel_target(entry: &Value, target: Option<&OrderReference>) -> bool {
    match target {
        Some(OrderReference::Id(id)) => entry["orderID"].as_u64() == Some(*id),
        Some(OrderReference::ClientId(id)) => entry["clOrdID"].as_str() == Some(id.as_str()),
        None => false,
    }
}

fn check_code(response: &Value, reference: &str) -> Result<()> {
    let code = response
        .get("code")
        .and_then(Value::as_i64)
        .ok_or_else(|| {
            Error::new(
                ErrorKind::SubmissionUnknown,
                "submission response is missing code",
            )
            .with_reference(reference)
        })?;
    if code == 0 {
        return Ok(());
    }
    let message = response
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("request rejected");
    // An internal server error leaves the submission outcome unknown.
    if message.starts_with("internal server error:") {
        return Err(Error::new(
            ErrorKind::SubmissionUnknown,
            "submission result unavailable",
        )
        .with_reference(reference));
    }
    Err(Error::new(
        ErrorKind::BusinessRejected,
        format!("trading code {code}: {message}"),
    )
    .with_reference(reference))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trading::advanced::{AdvancedAction, StrategyCancel};
    use crate::{Market, Network};
    use serde_json::json;

    #[test]
    fn strategy_cancel_receipts_use_the_prepared_target_independently_of_preview() {
        let target = StrategyCancel {
            account_id: 1,
            symbol_id: 2,
            order_id: 42,
        };
        for request in [
            AdvancedAction::CancelDca(target.clone()),
            AdvancedAction::CancelTwap(target),
        ] {
            let mut action = request.prepare(Network::Testnet, Market::Spot).unwrap();
            action.replace_test_preview(Value::Null);
            let receipt = |id| json!({"code":0,"data":{"code":0,"orderID":id}});
            assert_eq!(
                decode_submission(&action, receipt(42)).unwrap().reference,
                "42"
            );
            let error = decode_submission(&action, receipt(43)).unwrap_err();
            assert_eq!(error.kind, ErrorKind::SubmissionUnknown);
            assert_eq!(error.reference.as_deref(), Some("42"));
        }
    }
}
