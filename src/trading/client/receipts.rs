use crate::trading::{
    actions::kind::ActionKind,
    signing::{OrderReference, PreparedAction},
};
use crate::{Error, ErrorKind, Result};

use serde::Serialize;
use serde_json::Value;

/// Gateway acknowledgement, including individual outcomes for batch requests.
#[derive(Debug, Serialize)]
pub struct Submission {
    pub status: &'static str,
    pub reference: String,
    pub data: Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<BatchItem>,
}

/// Outcome for one request within a batch that can partially succeed.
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
        ActionKind::NewOrder | ActionKind::CancelOrder
            if action.market() == crate::Market::Spot =>
        {
            check_direct_spot_order(&data, action)?;
        }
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
        ActionKind::ModifyStops(targets) | ActionKind::ModifyDcas(targets) => {
            items = modification_items(&data, targets, reference)?;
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
            // Nova returns the default req_i_d = 0 on a successful transfer.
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
        | ActionKind::UpdateMargin
        | ActionKind::UpdateCredit => {}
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

fn check_direct_spot_order(data: &Value, action: &PreparedAction) -> Result<()> {
    let reference = action.reference();
    let expected = action.spot_cancel_id().unwrap_or(reference);
    if data["clOrdID"].as_str() != Some(expected) {
        return Err(Error::new(
            ErrorKind::SubmissionUnknown,
            "gateway did not echo the client request ID",
        )
        .with_reference(reference));
    }
    if data.get("code").is_some() {
        check_code(data, reference)?;
    }
    check_positive_order_id(data, reference)?;
    check_order_target(data, reference, action, 0)
}

fn modification_items(
    data: &Value,
    targets: &[OrderReference],
    reference: &str,
) -> Result<Vec<BatchItem>> {
    let unknown =
        |message| Error::new(ErrorKind::SubmissionUnknown, message).with_reference(reference);
    let entries = data
        .as_array()
        .ok_or_else(|| unknown("batch result is not an array"))?;
    // The gateway preserves input order and can omit IDs on failed rows.
    if entries.len() != targets.len() {
        return Err(unknown(
            "modification batch result does not contain one row per request",
        ));
    }
    Ok(targets
        .iter()
        .zip(entries)
        .map(|(target, entry)| {
            let reference = target.to_string();
            let result = if conflicts_with_target(entry, target) {
                Err(Error::new(
                    ErrorKind::SubmissionUnknown,
                    "gateway returned a different modification target",
                )
                .with_reference(&reference))
            } else {
                check_code(entry, &reference)
                    .and_then(|()| check_positive_order_id(entry, &reference))
            };
            batch_item(reference, Some(entry), result)
        })
        .collect())
}

fn check_positive_order_id(data: &Value, reference: &str) -> Result<()> {
    if data["orderID"].as_u64().is_some_and(|id| id > 0) {
        return Ok(());
    }
    Err(Error::new(
        ErrorKind::SubmissionUnknown,
        "gateway did not return a positive order ID",
    )
    .with_reference(reference))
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
            batch_item(reference.clone(), entry, result)
        })
        .collect()
}

fn batch_item(reference: String, entry: Option<&Value>, result: Result<()>) -> BatchItem {
    let status = match &result {
        Ok(()) => "accepted",
        Err(error) if error.kind == ErrorKind::BusinessRejected => "rejected",
        Err(_) => "unknown",
    };
    BatchItem {
        reference,
        status,
        data: entry.cloned(),
        error: result.err(),
    }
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
    check_order_target(entry, reference, action, index)?;
    check_code(entry, reference)
}

fn check_order_target(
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
    Ok(())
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
    fn extended_actions_use_signed_fields_and_receipts_independently_of_preview() {
        use crate::trading::{
            advanced::Credit,
            signing::{CancelRequest, OrderKind, OrderRequest, Side},
            transfer::{Transfer, TransferCoin, TransferRoute},
            types::Symbol,
        };

        let network = Network::Testnet;
        let symbol: Symbol =
            serde_json::from_str(include_str!("../../../tests/fixtures/symbol.json")).unwrap();
        let order = OrderRequest {
            account_id: 42,
            client_order_id: "place".into(),
            side: Side::Buy,
            order: OrderKind::MarketQuantity {
                quantity: "0.001".parse().unwrap(),
            },
            reduce_only: false,
        }
        .prepare(network, Market::Spot, &symbol)
        .unwrap()
        .into_spot_single()
        .unwrap();
        let cancel = CancelRequest {
            account_id: 42,
            cancel_id: Some("cancel".into()),
            target: OrderReference::Id(7),
        }
        .prepare(network, Market::Spot, &symbol)
        .unwrap()
        .into_spot_single()
        .unwrap();
        let transfer = |route| {
            Transfer {
                id: 321,
                from_account_id: 42,
                coin: TransferCoin {
                    id: 0,
                    name: "USDC".into(),
                    precision: 6,
                },
                amount: 1.into(),
                route,
            }
            .prepare(network)
            .unwrap()
        };
        let prepare = |market, action: AdvancedAction| action.prepare(network, market).unwrap();
        let cases = [
            (
                prepare(Market::Perps, AdvancedAction::Credit(Credit { account_id: 42, amount: (-1).into() })),
                "updateCredit:42", Value::Null, "updateCredit:42", &[][..],
            ),
            (
                prepare(Market::Perps, AdvancedAction::ModifyStops(serde_json::from_value(json!({
                    "accountID":42,"orders":[
                        {"symbolID":1,"orderID":7,"stop":{"stopPrice":"10"}},
                        {"symbolID":1,"clOrdID":"7","stop":{"stopPrice":"11"}}
                    ]
                })).unwrap())),
                "7,7", json!([{"code":0,"orderID":7},{"code":0,"orderID":8,"clOrdID":"7"}]),
                "7,7", &["7", "7"][..],
            ),
            (
                prepare(Market::Spot, AdvancedAction::ModifyDcas(serde_json::from_value(json!({
                    "accountID":42,"orders":[{"symbolID":1,"orderID":7,"dca":{"expiresAt":123456}}]
                })).unwrap())),
                "7", json!([{"code":0,"orderID":7}]), "7", &["7"][..],
            ),
            (
                prepare(Market::Perps, AdvancedAction::StartTwap(serde_json::from_value(json!({
                    "accountID":42,"symbolID":1,"side":1,"quantity":"2","minutes":5,"randomize":false,
                    "reduceOnly":false,"trigger":{"p":"9","a":true},"limitPrice":"10"
                })).unwrap())),
                "newTwapOrder:42", json!({"orderID":21}), "21", &[][..],
            ),
            (
                prepare(Market::Spot, AdvancedAction::StartDca(serde_json::from_value(json!({
                    "accountID":42,"symbolID":1,"side":1,"amount":"20","schedule":{"kind":"daily","hour":1},
                    "randomize":false,"immediate":false,"expiresAt":123456
                })).unwrap())),
                "newDcaOrder:42", json!({"code":0,"orderID":21}), "21", &[][..],
            ),
            (order, "place", json!({"orderID":7,"clOrdID":"place"}), "place", &[][..]),
            (cancel, "7", json!({"orderID":7,"clOrdID":"cancel"}), "7", &[][..]),
            (
                transfer(TransferRoute::Internal { market: Market::Spot, to_account_id: 43 }),
                "321", json!({"id":321}), "321", &[][..],
            ),
            (
                transfer(TransferRoute::Subaccount { market: Market::Perps, to_account_id: 43 }),
                "321", json!({"id":"321"}), "321", &[][..],
            ),
        ];
        for (mut action, reference, data, receipt_reference, item_references) in cases {
            let body = action.body().to_owned();
            let digest = action.digest(123);
            for preview in [
                Value::Null,
                json!({"action":"cancelOrder","market":"spot","account_id":99,"reference":"wrong",
                    "client_order_id":"wrong","cancel_id":"wrong","order_id":99,"id":99,
                    "parameters":{"accountID":99,"orderID":99,"clOrdID":"wrong","amount":"99",
                        "orders":[{"symbolID":99,"orderID":99}],"trigger":{"p":"99","a":false},
                        "limitPrice":"99","expiresAt":99},
                    "items":[{"reference":"wrong","orderID":99}]}),
            ] {
                action.replace_test_preview(preview);
                assert_eq!(action.body(), body);
                assert_eq!(action.digest(123), digest);
                assert_eq!(action.reference(), reference);
                let receipt = decode_submission(&action, json!({"code":0,"data":data})).unwrap();
                assert_eq!(receipt.status, "submitted");
                assert_eq!(receipt.reference, receipt_reference);
                assert_eq!(receipt.data, data);
                assert_eq!(receipt.items.len(), item_references.len());
                for ((item, expected), row) in receipt
                    .items
                    .iter()
                    .zip(item_references)
                    .zip(data.as_array().into_iter().flatten())
                {
                    assert_eq!(item.reference, *expected);
                    assert_eq!(item.status, "accepted");
                    assert_eq!(item.data.as_ref(), Some(row));
                }
            }
        }
    }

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
