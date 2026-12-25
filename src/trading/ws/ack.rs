use super::subscription::{
    Channel, Subscription, canonical_interval, parse_positive_decimal, parse_push_interval_ms,
};

use serde_json::Value;
use std::collections::HashSet;

enum AckTarget<'a> {
    Unfiltered,
    Symbol(&'a str),
    Symbols(HashSet<&'a str>),
    Coins(HashSet<&'a str>),
}

pub(super) struct PendingAcks<'a> {
    request: &'a Subscription,
    target: Option<AckTarget<'a>>,
}

impl<'a> PendingAcks<'a> {
    pub(super) fn new(request: &'a Subscription) -> Self {
        let target = if let Some((list, singular)) = request.channel.list_fields()
            && let Some(names) = request.params.get(list).and_then(Value::as_array)
        {
            let names: HashSet<_> = names.iter().filter_map(Value::as_str).collect();
            if names.is_empty() {
                AckTarget::Unfiltered
            } else if singular == "coin" {
                AckTarget::Coins(names)
            } else {
                AckTarget::Symbols(names)
            }
        } else if request.channel.has_single_symbol() {
            AckTarget::Symbol(
                request.params["symbol"]
                    .as_str()
                    .expect("validated symbol subscription"),
            )
        } else {
            // All-market and unfiltered account streams receive one ACK without a target name.
            AckTarget::Unfiltered
        };
        Self {
            request,
            target: Some(target),
        }
    }

    pub(super) fn is_complete(&self) -> bool {
        self.target.is_none()
    }

    pub(super) fn acknowledge(&mut self, message: &Value) -> bool {
        let result = &message["result"];
        if self.is_complete() || !self.matches_request(result) {
            return false;
        }

        let complete = match (self.target.as_mut(), &result["symbol"], &result["coin"]) {
            (Some(AckTarget::Unfiltered), Value::Null, Value::Null) => true,
            (Some(AckTarget::Symbol(expected)), Value::String(symbol), Value::Null)
                if symbol.as_str() == *expected =>
            {
                true
            }
            (Some(AckTarget::Symbols(names)), Value::String(name), Value::Null)
            | (Some(AckTarget::Coins(names)), Value::Null, Value::String(name)) => {
                names.remove(name.as_str()) && names.is_empty()
            }
            _ => false,
        };
        if complete {
            self.target = None;
        }
        complete
    }

    fn matches_request(&self, result: &Value) -> bool {
        let channel = self.request.channel;
        let params = &self.request.params;
        if result["channel"].as_str() != Some(channel.name()) {
            return false;
        }
        if channel.is_account() {
            let user_matches = result["user"]
                .as_str()
                .zip(params.get("user").and_then(Value::as_str))
                .is_some_and(|(actual, expected)| actual.eq_ignore_ascii_case(expected));
            let account_matches = params
                .get("accountID")
                .and_then(Value::as_u64)
                .is_none_or(|id| result["accountID"].as_u64() == Some(id));
            if !user_matches || !account_matches {
                return false;
            }
        }

        // Gateways can omit options in an ACK. When echoed, match the effective request.
        if matches!(channel, Channel::Candle)
            && let Some(interval) = result.get("interval")
            && interval.as_str().and_then(canonical_interval)
                != params["interval"].as_str().and_then(canonical_interval)
        {
            return false;
        }
        if let Some(default) = channel.default_book_level()
            && let Some(level) = result.get("level")
            && level.as_u64()
                != Some(
                    params
                        .get("level")
                        .and_then(Value::as_u64)
                        .unwrap_or(default),
                )
        {
            return false;
        }
        if matches!(channel, Channel::L2Book)
            && let Some(expected) = params.get("tickSize").and_then(parse_positive_decimal)
            && let Some(actual) = result.get("tickSize")
            && parse_positive_decimal(actual) != Some(expected)
        {
            return false;
        }
        if !channel.push_intervals().is_empty()
            && let Some(expected) = params.get("pushInterval").and_then(parse_push_interval_ms)
            && let Some(actual) = result.get("pushInterval")
            && parse_push_interval_ms(actual) != Some(expected)
        {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Channel, PendingAcks, Subscription, Value};
    use serde_json::{from_str, json};

    type Case = (
        Channel,
        serde_json::Map<String, Value>,
        Value,
        Vec<(String, Value)>,
    );

    #[test]
    fn only_matching_targets_and_echoed_options_complete_an_ack() {
        let cases = r#"[
            ["candle", {"symbol":"BTC-USD","interval":"1D","pushInterval":"2000ms"},
                {"symbol":"BTC-USD","interval":"1d","pushInterval":"2000ms"},
                [["interval","3d"],["interval",null],["pushInterval","5000ms"]]],
            ["candle", {"symbol":"BTC-USD","interval":"1M"}, {"symbol":"BTC-USD"}, [["interval","1m"]]],
            ["l2Book", {"symbol":"BTC-USD","tickSize":"0.10","pushInterval":"0500ms"},
                {"symbol":"BTC-USD","level":20,"tickSize":0.1,"pushInterval":"500ms"},
                [["level",10],["level",null],["tickSize","0.2"],["pushInterval","1000ms"]]],
            ["l4Book", {"symbol":"BTC-USD","level":20}, {"symbol":"BTC-USD","level":20},
                [["level",10],["level",null]]],
            ["accountTrade", {"user":"0xabcdef0000000000000000000000000000000000","accountID":7,"symbols":[]},
                {"user":"0xABCDEF0000000000000000000000000000000000","accountID":7},
                [["channel","accountOrderUpdate"],["user","0xabcdef0000000000000000000000000000000001"],
                 ["accountID",8],["symbol","BTC-USD"],["symbol",""]]]
        ]"#;
        for (channel, params, mut ack, mismatches) in from_str::<Vec<Case>>(cases).unwrap() {
            let request = Subscription::new(channel, params).unwrap();
            let mut pending = PendingAcks::new(&request);
            ack["channel"] = json!(channel);
            for (field, wrong) in mismatches {
                let mut mismatch = ack.clone();
                mismatch[&field] = wrong.clone();
                assert!(
                    !pending.acknowledge(&json!({"result":mismatch})),
                    "{channel:?} {field}={wrong}"
                );
                assert!(!pending.is_complete());
            }
            assert!(pending.acknowledge(&json!({"result":ack})), "{channel:?}");
            assert!(pending.is_complete());
        }
    }
}
