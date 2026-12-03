use alloy::{
    primitives::{Signature, hex},
    signers::local::PrivateKeySigner,
};
use serde_json::Value;
use sodex_sdk::{
    Address, Market, Network,
    trading::{
        authorization::{Authorization, KeyPolicy, RegisterKey},
        signing::{Nonce, OrderKind, OrderRequest, Side},
        types::Symbol,
    },
};

#[tokio::test]
async fn order_signature_matches_reference_vector() {
    let expected: Value =
        serde_json::from_str(include_str!("fixtures/trading-signing.json")).unwrap();
    let symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    let order = OrderRequest {
        account_id: 12345,
        client_order_id: "my-order-1".into(),
        side: Side::Buy,
        order: OrderKind::MarketQuantity {
            quantity: "0.001".parse().unwrap(),
        },
        reduce_only: false,
    };
    let action = order
        .prepare(Network::Mainnet, Market::Perps, &symbol)
        .unwrap();
    let signer = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();
    let nonce = expected["nonce"].as_u64().unwrap();

    assert_eq!(action.payload_hash().to_string(), expected["payload_hash"]);
    assert_eq!(action.digest(nonce).to_string(), expected["digest"]);
    assert_eq!(
        action.sign(&signer, nonce).await.unwrap(),
        expected["typed_signature"]
    );
    assert_eq!(action.preview()["status"], "preview");
}

#[tokio::test]
async fn universal_api_key_registration_recovers_owner_with_reference_digest() {
    let authorization = Authorization::Register(RegisterKey {
        account_id: 42,
        name: "sdk-vector".into(),
        public_key: "0x1234567890abcdef1234567890abcdef12345678"
            .parse()
            .unwrap(),
        expires_at: 1_796_000_000_000,
        policy: KeyPolicy::Standard,
    });
    let network = Network::Testnet;
    let chain_id = network.chain_id();
    let nonce = 1_795_999_000_000;
    let signer = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();

    // Reference digest uses the declared EIP-712 field order.
    let reference_digest = "0xac446bff208b5ecf0193589baa430040f9671f83eaa53e2921a3f0cdb0afb368"
        .parse()
        .unwrap();
    assert_eq!(
        authorization.digest(network, chain_id, nonce).unwrap(),
        reference_digest
    );
    let wire = hex::decode(
        authorization
            .sign(network, chain_id, nonce, &signer)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(wire.len(), 66);
    assert_eq!(wire[0], 2);
    assert!(wire[65] <= 1);
    let signature = Signature::try_from(&wire[1..]).unwrap();
    assert_eq!(
        signature
            .recover_address_from_prehash(&reference_digest)
            .unwrap(),
        signer.address()
    );
}

#[test]
fn notional_exemption_and_quote_precision_match_gateway_rules() {
    use sodex_sdk::trading::signing::{PerpsStopRequest, TimeInForce};
    let network = Network::Testnet;
    let mut symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    symbol.quote_coin_precision = Some(2);
    let mut request = OrderRequest {
        account_id: 42,
        client_order_id: "close-small".into(),
        side: Side::Sell,
        reduce_only: false,
        order: OrderKind::Limit {
            price: 100.into(),
            quantity: "0.01".parse().unwrap(),
            time_in_force: TimeInForce::Gtc,
        },
    };
    assert!(request.prepare(network, Market::Perps, &symbol).is_err());
    request.reduce_only = true;
    let action = request.prepare(network, Market::Perps, &symbol).unwrap();
    assert_eq!(
        action.preview()["estimated_notional"]
            .as_str()
            .unwrap()
            .parse::<sodex_sdk::Decimal>()
            .unwrap(),
        1.into()
    );
    assert!(request.prepare(network, Market::Spot, &symbol).is_err());
    request.order = OrderKind::MarketFunds {
        funds: "1.0100".parse().unwrap(),
    };
    assert!(request.prepare(network, Market::Perps, &symbol).is_ok());
    request.order = OrderKind::MarketFunds {
        funds: "5.001".parse().unwrap(),
    };
    assert!(request.prepare(network, Market::Perps, &symbol).is_err());
    request.reduce_only = false;
    request.side = Side::Buy;
    assert!(request.prepare(network, Market::Spot, &symbol).is_err());

    let mut stop: PerpsStopRequest = serde_json::from_value(serde_json::json!({
        "account_id":42,"side":"sell","reduce_only":false,
        "stop":{"client_order_id":"small-stop","stop_type":"stop_loss","stop_price":"101","limit_price":"100","quantity":"0.01"}
    })).unwrap();
    assert!(stop.prepare(network, &symbol).is_err());
    stop.reduce_only = true;
    assert!(stop.prepare(network, &symbol).is_ok());

    symbol.price_precision = Some(-1);
    assert!(stop.prepare(network, &symbol).is_err()); // 101 is not a multiple of ten
    stop.stop.stop_price = 110.into();
    assert!(stop.prepare(network, &symbol).is_ok());
    symbol.quantity_precision = Some(1);
    request.order = OrderKind::MarketQuantity {
        quantity: "0.01".parse().unwrap(),
    };
    assert!(request.prepare(network, Market::Spot, &symbol).is_err());
    symbol.quantity_precision = Some(2);
    symbol.min_quantity = "0.02".parse().unwrap();
    assert!(request.prepare(network, Market::Spot, &symbol).is_err());
    request.order = OrderKind::MarketQuantity {
        quantity: "0.0200".parse().unwrap(),
    };
    assert!(request.prepare(network, Market::Spot, &symbol).is_ok());
    symbol.market_max_quantity = "0.01".parse().unwrap();
    assert!(request.prepare(network, Market::Spot, &symbol).is_err());
}

#[test]
fn simultaneous_nonce_allocations_are_unique() {
    let address = Address::repeat_byte(0x77);
    let mut nonces = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let counter = Nonce::for_signer(address);
                    (0..32).map(|_| counter.next().unwrap()).collect::<Vec<_>>()
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect::<Vec<_>>()
    });
    nonces.sort_unstable();
    assert!(nonces.windows(2).all(|pair| pair[0] < pair[1]));
    let final_nonce = Nonce::for_signer(address).next().unwrap();
    assert!(final_nonce > *nonces.last().unwrap());
}

#[test]
fn dca_wire_matches_gateway_vector() {
    use sodex_sdk::trading::advanced::{AdvancedAction, Dca};
    let wire = r#"{"accountID":42,"symbolID":7,"side":2,"amount":"100.123456","schedule":{"kind":"interval","hour":4},"randomize":false,"immediate":true}"#;
    let body: Dca = serde_json::from_str(wire).unwrap();
    let action = AdvancedAction::StartDca(body)
        .prepare(Network::Mainnet, Market::Spot)
        .unwrap();
    assert_eq!(action.body(), wire);
    assert_eq!(
        action.payload_hash().to_string(),
        "0x066c7cb5be03c06ea4c155d24ebd57589a648e9e4348f54ab76f50f9ad469bbf"
    );
}

#[test]
fn perps_stop_and_bracket_preserve_wire_fields_and_references() {
    use sodex_sdk::trading::signing::{PerpsBracketRequest, PerpsStopRequest};
    let symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    let stop = serde_json::json!({"client_order_id":"stop-1","stop_type":"stop_loss","stop_price":"49000"});
    let request: PerpsStopRequest = serde_json::from_value(serde_json::json!({
        "account_id":42,"side":"sell","reduce_only":true,"stop":stop
    }))
    .unwrap();
    let prepared = request.prepare(Network::Testnet, &symbol).unwrap();
    assert_eq!(
        prepared.body(),
        concat!(
            r#"{"accountID":42,"symbolID":1,"orders":[{"clOrdID":"stop-1","modifier":2,"side":2,"type":2,"timeInForce":3,"#,
            r#""stopPrice":"49000","stopType":1,"triggerType":2,"reduceOnly":true,"positionSide":1}]}"#,
        )
    );
    assert!(
        PerpsStopRequest {
            reduce_only: false,
            ..request
        }
        .prepare(Network::Testnet, &symbol)
        .is_err()
    );

    let mut bracket: PerpsBracketRequest = serde_json::from_value(serde_json::json!({
        "entry":{"account_id":42,"client_order_id":"entry-1","side":"buy","reduce_only":false,
            "order":{"type":"limit","price":"50000","quantity":"0.001","time_in_force":"post_only"}},
        "stops":[stop,{"client_order_id":"take-1","stop_type":"take_profit","stop_price":"51000"}]
    })).unwrap();
    let action = bracket.prepare(Network::Testnet, &symbol).unwrap();
    let wire: Value = serde_json::from_str(action.body()).unwrap();
    assert_eq!(action.reference(), "entry-1,stop-1,take-1");
    assert_eq!(wire["orders"][0]["modifier"], 3);
    assert_eq!(wire["orders"][1]["modifier"], 4);
    assert_eq!(wire["orders"][1]["quantity"], "0.001");
    assert_eq!(wire["orders"][2]["stopType"], 2);
    assert_eq!(wire["orders"][2]["reduceOnly"], true);
    assert!(sodex_sdk::trading::advanced::prepare_batch(&[action]).is_err());
    bracket.stops[1].stop_type = bracket.stops[0].stop_type;
    assert!(bracket.prepare(Network::Testnet, &symbol).is_err());
}

#[test]
fn typed_market_metadata_prepares_the_same_order_as_the_compatibility_model() {
    use sodex_sdk::trading::types::{PerpsSymbol, SpotSymbol};
    let order = OrderRequest {
        account_id: 42,
        client_order_id: "typed-order".into(),
        side: Side::Buy,
        order: OrderKind::MarketQuantity {
            quantity: "0.001".parse().unwrap(),
        },
        reduce_only: false,
    };
    for (market, fixture) in [
        (
            Market::Spot,
            include_str!("fixtures/testnet-spot-symbols.json"),
        ),
        (
            Market::Perps,
            include_str!("fixtures/testnet-perps-symbols.json"),
        ),
    ] {
        let envelope: Value = serde_json::from_str(fixture).unwrap();
        let raw = &envelope["data"][0];
        let network = Network::Testnet;
        let legacy: Symbol = serde_json::from_value(raw.clone()).unwrap();
        let reference = order.prepare(network, market, &legacy).unwrap();
        let typed = match market {
            Market::Perps => {
                let symbol: PerpsSymbol = serde_json::from_value(raw.clone()).unwrap();
                assert!(order.prepare(network, Market::Spot, &symbol).is_err());
                order.prepare_perps(network, &symbol)
            }
            Market::Spot => {
                let symbol: SpotSymbol = serde_json::from_value(raw.clone()).unwrap();
                assert!(order.prepare(network, Market::Perps, &symbol).is_err());
                order.prepare_spot(network, &symbol)
            }
        }
        .unwrap();
        assert_eq!(typed.body(), reference.body());
        assert_eq!(typed.preview(), reference.preview());
        assert_eq!(typed.payload_hash(), reference.payload_hash());
    }
}

#[tokio::test]
async fn builder_attribution_uses_gateway_field_order_and_is_signed() {
    use alloy::primitives::keccak256;
    use sodex_sdk::trading::{advanced::prepare_batch, signing::OrderBuilder};

    let symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    let request = OrderRequest {
        account_id: 42,
        client_order_id: "builder-one".into(),
        side: Side::Buy,
        order: OrderKind::MarketQuantity {
            quantity: "0.001".parse().unwrap(),
        },
        reduce_only: false,
    };
    let second = OrderRequest {
        client_order_id: "builder-two".into(),
        ..request.clone()
    };
    let builder = OrderBuilder { id: 456, fee: 10 };
    let signer = PrivateKeySigner::from_slice(&[0x22; 32]).unwrap();
    for (market, body) in [
        (
            Market::Spot,
            r#"{"accountID":42,"orders":[{"symbolID":1,"clOrdID":"builder-one","side":1,"type":2,"timeInForce":3,"quantity":"0.001"}],"builder":{"id":456,"fee":10}}"#,
        ),
        (
            Market::Perps,
            r#"{"accountID":42,"symbolID":1,"orders":[{"clOrdID":"builder-one","modifier":1,"side":1,"type":2,"timeInForce":3,"quantity":"0.001","reduceOnly":false,"positionSide":1}],"builder":{"id":456,"fee":10}}"#,
        ),
    ] {
        let prepare =
            |builder| request.prepare_with_builder(Network::Testnet, market, &symbol, builder);
        let action = prepare(builder).unwrap();
        assert_eq!(action.body(), body);
        assert_eq!(
            action.payload_hash(),
            keccak256(format!(
                r#"{{"type":"{}","params":{body}}}"#,
                action.action()
            ))
        );
        let encoded = action.sign(&signer, 123).await.unwrap();
        let signature: Signature = encoded.strip_prefix("0x01").unwrap().parse().unwrap();
        assert_eq!(
            signature
                .recover_address_from_prehash(&action.digest(123))
                .unwrap(),
            signer.address()
        );
        for change in [
            OrderBuilder { id: 457, ..builder },
            OrderBuilder { fee: 11, ..builder },
        ] {
            assert_ne!(prepare(change).unwrap().digest(123), action.digest(123));
        }
        assert!(prepare(OrderBuilder { id: 0, ..builder }).is_err());
        assert!(
            prepare(OrderBuilder {
                fee: 2001,
                ..builder
            })
            .is_err()
        );
        let other = second
            .prepare_with_builder(Network::Testnet, market, &symbol, builder)
            .unwrap();
        let batch = prepare_batch(&[action.clone(), other]).unwrap();
        let value: Value = serde_json::from_str(batch.body()).unwrap();
        assert_eq!(value["builder"], serde_json::json!({"id":456,"fee":10}));
        assert!(
            value["orders"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o.get("builder").is_none())
        );
        let other_builder = second
            .prepare_with_builder(
                Network::Testnet,
                market,
                &symbol,
                OrderBuilder { fee: 11, ..builder },
            )
            .unwrap();
        assert!(prepare_batch(&[action.clone(), other_builder]).is_err());
        let plain = second.prepare(Network::Testnet, market, &symbol).unwrap();
        let mixed = prepare_batch(&[action, plain]);
        assert!(mixed.is_err());
    }
}

#[test]
fn scaled_inputs_match_reference_payload_hashes_and_exchange_digests() {
    use sodex_sdk::trading::{advanced::AdvancedAction, signing::OrderBuilder};

    fn pad_decimals(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                for (key, field) in fields {
                    if matches!(
                        key.as_str(),
                        "price" | "quantity" | "amount" | "minPrice" | "maxPrice" | "stopPrice"
                    ) {
                        let n = field.as_str().unwrap();
                        *field = Value::String(if n.contains('.') {
                            format!("{n}00")
                        } else {
                            format!("{n}.00")
                        });
                    } else {
                        pad_decimals(field);
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(pad_decimals),
            _ => {}
        }
    }

    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/exchange-signing-vectors.json")).unwrap();
    let nonce = fixture["nonce"].as_u64().unwrap();
    let symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let name = case["action"].as_str().unwrap();
        let mut params = case["params"].clone();
        pad_decimals(&mut params);
        let action = if name == "newOrder" {
            OrderRequest {
                account_id: 42,
                client_order_id: "builder-one".into(),
                side: Side::Buy,
                order: OrderKind::MarketQuantity {
                    quantity: "0.00100".parse().unwrap(),
                },
                reduce_only: false,
            }
            .prepare_with_builder(
                Network::Testnet,
                Market::Perps,
                &symbol,
                OrderBuilder { id: 456, fee: 10 },
            )
            .unwrap()
        } else {
            let action = match name {
                "updateMargin" => AdvancedAction::Margin(serde_json::from_value(params).unwrap()),
                "updateCollateral" => {
                    AdvancedAction::Collateral(serde_json::from_value(params).unwrap())
                }
                "replaceOrder" => AdvancedAction::Replace(serde_json::from_value(params).unwrap()),
                "modifyOrder" => {
                    AdvancedAction::ModifyStop(serde_json::from_value(params).unwrap())
                }
                "newTwapOrder" => {
                    AdvancedAction::StartTwap(serde_json::from_value(params).unwrap())
                }
                "newDcaOrder" => AdvancedAction::StartDca(serde_json::from_value(params).unwrap()),
                _ => panic!("unknown signing vector {name}"),
            };
            action.prepare(Network::Testnet, Market::Perps).unwrap()
        };
        assert_eq!(action.action(), name);
        assert_eq!(
            serde_json::from_str::<Value>(action.body()).unwrap(),
            case["params"],
            "{name}"
        );
        assert_eq!(
            action.payload_hash().to_string(),
            case["payload_hash"],
            "{name}"
        );
        assert_eq!(action.digest(nonce).to_string(), case["digest"], "{name}");
    }
}

#[test]
fn signed_actions_enforce_normalized_gateway_decimal_bounds() {
    use sodex_sdk::{
        Decimal,
        trading::advanced::{AdvancedAction, Collateral, Margin, ModifyStop},
    };
    let prepare = |action: AdvancedAction| action.prepare(Network::Testnet, Market::Perps);
    for (value, valid) in [
        ("-1000000000000000000.9", true),
        ("1000000000000000001", false),
        ("-1000000000000000001", false),
        ("0.0000000000000000010", true),
        ("-0.0000000000000000001", false),
    ] {
        let amount = Decimal::from_str_exact(value).unwrap();
        assert_eq!(
            prepare(AdvancedAction::Margin(Margin {
                account_id: 1,
                symbol_id: 2,
                amount
            }))
            .is_ok(),
            valid,
            "{value}"
        );
        assert_eq!(
            prepare(AdvancedAction::Collateral(Collateral {
                account_id: 1,
                coin_id: 2,
                amount
            }))
            .is_ok(),
            valid,
            "{value}"
        );
        assert_eq!(
            prepare(AdvancedAction::ModifyStop(ModifyStop {
                account_id: 1,
                symbol_id: 2,
                order_id: Some(3),
                cl_ord_id: None,
                price: None,
                quantity: None,
                stop_price: Some(amount.abs())
            }))
            .is_ok(),
            valid,
            "{value}"
        );
    }
    assert!(
        prepare(AdvancedAction::Collateral(Collateral {
            account_id: 1,
            coin_id: 0,
            amount: Decimal::ONE
        }))
        .is_err()
    );
}

#[test]
fn order_and_strategy_wire_fields_reject_excess_scale_with_permissive_metadata() {
    use sodex_sdk::{
        Decimal, ErrorKind,
        trading::{
            advanced::{AdvancedAction, Dca, Twap},
            signing::TimeInForce,
        },
    };
    let mut symbol: Symbol = serde_json::from_str(include_str!("fixtures/symbol.json")).unwrap();
    let fine = Decimal::new(1, 19);
    symbol.tick_size = fine;
    symbol.step_size = fine;
    let quantity = Decimal::ONE + fine;
    let price = Decimal::from(100) + fine;
    for order in [
        OrderKind::MarketFunds { funds: price },
        OrderKind::MarketQuantity { quantity },
        OrderKind::Limit {
            price,
            quantity: Decimal::ONE,
            time_in_force: TimeInForce::Gtc,
        },
    ] {
        let request = OrderRequest {
            account_id: 1,
            client_order_id: "wire-test".into(),
            side: Side::Buy,
            order,
            reduce_only: false,
        };
        let error = request
            .prepare(Network::Testnet, Market::Spot, &symbol)
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
        assert!(error.message.contains("decimal bounds"), "{error}");
    }
    let twap = Twap {
        account_id: 1,
        symbol_id: 2,
        side: 1,
        quantity,
        minutes: 5,
        randomize: false,
        reduce_only: None,
    };
    assert!(
        AdvancedAction::StartTwap(twap)
            .prepare(Network::Testnet, Market::Spot)
            .is_err()
    );
    let dca: Dca = serde_json::from_value(serde_json::json!({"accountID":1,"symbolID":2,"side":1,"amount":"100","schedule":{"kind":"daily","hour":0},"randomize":false,"immediate":true})).unwrap();
    for request in [
        Dca {
            amount: price,
            ..dca.clone()
        },
        Dca {
            min_price: Some(price),
            ..dca.clone()
        },
        Dca {
            max_price: Some(price),
            ..dca
        },
    ] {
        assert!(
            AdvancedAction::StartDca(request)
                .prepare(Network::Testnet, Market::Spot)
                .is_err()
        );
    }
}
