use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Command, Output, Stdio},
};

const OWNER: &str = "0x1111111111111111111111111111111111111111";
const OFFLINE: &str = "http://127.0.0.1:1";

fn command(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sodex"));
    command
        .env_remove("SODEX_GATEWAY_URL")
        .env_remove("SODEX_RPC_URL")
        .env_remove("SODEX_WS_URL")
        .args(args);
    command
}

fn invoke(args: &[&str]) -> Output {
    command(args).output().unwrap()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

fn run_at(gateway: &str, args: &[&str]) -> Value {
    let prefix: &[&str] = &["--format=json", "--gateway-url", gateway];
    let output = invoke(&[prefix, args].concat());
    assert!(output.status.success(), "{args:?}: {output:?}");
    json(&output)["data"].take()
}

#[test]
fn closed_stdout_exits_successfully() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    for args in [
        &["wallet", "list", path][..],
        &["--format=json", "wallet", "list", path],
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let output = command(args).stdout(Stdio::from(writer)).output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    for args in [
        &["--format=jsonl", "unknown-command"][..],
        &[
            "--format=json",
            "perps",
            "account",
            OWNER,
            "state",
            "--symbol=BTC",
        ],
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let output = command(args).stdout(Stdio::from(writer)).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(!output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn preview_exits_before_connecting_or_loading_a_signer() {
    let output = invoke(&[
        "--gateway-url",
        "http://127.0.0.1:1",
        "--rpc-url",
        "http://127.0.0.1:1",
        "--format",
        "json",
        "transfer",
        "evm-deposit",
        "perps",
        "--dry-run",
        "--from",
        "0x1111111111111111111111111111111111111111",
        "--token",
        "0x0000000000000000000000000000000000000000",
        "--raw-amount",
        "1000",
        "--max-total-fee",
        "123456789",
    ]);
    assert!(output.status.success(), "{:?}", output);
    let response = json(&output);
    assert_eq!(response["data"]["status"], "preview");
    assert_eq!(response["data"]["network"], "mainnet");
    assert_eq!(response["data"]["source"], "evm");
    assert_eq!(response["data"]["destination"], "perps");
    assert_eq!(response["data"]["raw_amount"], "1000");
    assert_eq!(response["data"]["fee_caps"]["max_total_fee"], 123456789);
    assert_eq!(
        response["data"]["call"]["to"],
        "0x0101010101010101010101010101010101010101"
    );
}

#[test]
fn unsupported_network_and_usage_errors_are_structured() {
    let output = invoke(&[
        "--network",
        "testnet",
        "--format",
        "json",
        "check",
        "service",
        "relayer",
    ]);
    assert!(!output.status.success());
    assert_eq!(json(&output)["error"]["kind"], "unsupported_network");
    let output = invoke(&["--format=json", "spot", "order", "place"]);
    assert!(!output.status.success());
    assert_eq!(json(&output)["error"]["kind"], "invalid_input");
    let output = invoke(&[
        "--format=jsonl",
        "perps",
        "stream",
        "candle",
        "--count",
        "0",
    ]);
    assert!(!output.status.success());
    assert_eq!(json(&output)["type"], "error");
    assert_eq!(json(&output)["error"]["kind"], "invalid_input");
}

#[test]
fn trading_preview_has_account_and_no_signer_dependency() {
    let output = invoke(&[
        "--format",
        "json",
        "api-key",
        "revoke",
        "spot",
        "withheld",
        "--account-id",
        "42",
        "--dry-run",
    ]);
    assert!(output.status.success());
    assert_eq!(json(&output)["data"]["account_id"], 42);
    assert_eq!(json(&output)["data"]["status"], "preview");
}

#[test]
fn named_wallets_share_the_foundry_directory_without_overwriting() {
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_sodex"))
            .env(
                if cfg!(windows) { "USERPROFILE" } else { "HOME" },
                home.path(),
            )
            .env("SODEX_RPC_URL", "unconfigured")
            .args(["--format", "json", "wallet"])
            .args(args)
            .output()
            .unwrap()
    };
    let output = run(&["list"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["data"], serde_json::json!([]));

    let path = home.path().join(".foundry").join("keystores").join("desk");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "existing wallet").unwrap();
    let output = run(&["list"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["data"], serde_json::json!([path]));

    for name in ["desk", "../outside", "nested/desk", ".", ".."] {
        let output = run(&["create", "--name", name]);
        assert!(!output.status.success(), "unexpected success for {name}");
        assert_eq!(json(&output)["error"]["kind"], "invalid_input");
    }
    assert_eq!(std::fs::read_to_string(path).unwrap(), "existing wallet");
}

#[test]
fn inexact_decimals_fail_during_argument_parsing() {
    for value in ["1.00000000000000000000000000001", "1e2"] {
        for (args, flag) in [
            (
                vec![
                    "perps",
                    "order",
                    "place",
                    "BTC-USD",
                    "--account-id",
                    "42",
                    "--client-id",
                    "maker",
                    "--side",
                    "buy",
                    "--keystore",
                    "missing",
                ],
                "--price",
            ),
            (
                vec![
                    "transfer",
                    "trading",
                    "perps-to-spot",
                    "--account-id",
                    "42",
                    "--id",
                    "7",
                    "--coin-id",
                    "1",
                    "--keystore",
                    "missing",
                ],
                "--amount",
            ),
        ] {
            let mut command = vec!["--format=json"];
            command.extend(args);
            command.extend([flag, value]);
            let output = invoke(&command);
            let error = &json(&output)["error"];
            assert_eq!(error["kind"], "invalid_input");
            assert!(
                error["message"]
                    .as_str()
                    .unwrap()
                    .contains("invalid exact decimal"),
                "{error}"
            );
        }
    }
}

#[test]
fn strategy_files_require_exact_decimal_values() {
    for amount in [r#""1e2""#, "1.00000000000000000000000000001"] {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        write!(file, r#"{{"accountID":42,"symbolID":1,"amount":{amount}}}"#).unwrap();
        let output = invoke(&[
            "--format=json",
            "perps",
            "advanced",
            "action",
            "margin",
            file.path().to_str().unwrap(),
            "--dry-run",
        ]);
        let error = &json(&output)["error"];
        assert_eq!(error["kind"], "invalid_input");
        assert!(
            error["message"]
                .as_str()
                .unwrap()
                .contains("invalid request JSON"),
            "{error}"
        );
    }
}

const CATALOG: &str = include_str!("fixtures/testnet-perps-symbols.json");

fn spot_catalog() -> Value {
    let mut catalog: Value = serde_json::from_str(CATALOG).unwrap();
    let spot_fields = json!({
        "baseCoinID":1, "baseCoinPrecision":null, "quoteCoinID":0,
        "pricePrecision":0, "quantityPrecision":5, "buyLimitUpRatio":"5",
        "sellLimitDownRatio":"0.8", "marketDeviationRatio":"0.1",
        "makerFee":"0.00035", "takerFee":"0.00065"
    });
    catalog["data"][0]
        .as_object_mut()
        .unwrap()
        .extend(spot_fields.as_object().unwrap().clone());
    catalog
}

fn serve_route(listener: &TcpListener, path: &str, body: &str) {
    let (mut socket, _) = listener.accept().unwrap();
    let mut request = BufReader::new(&socket).lines().map(Result::unwrap);
    let first = request.next().unwrap();
    assert_eq!(
        first
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim_end_matches('?'),
        path
    );
    for line in request {
        if line.is_empty() {
            break;
        }
    }
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
    .unwrap();
}

#[test]
fn gateway_and_filtered_reads_use_the_expected_routes() {
    let timestamp = 1_800_350_000_000_i64;
    let timestamp_arg = format!("--timestamp={timestamp}");
    let hours = json!({"market":"US","timezone":"America/New_York","referenceTimestamp":timestamp,
        "weekStartDate":"2027-01-18","weekEndDate":"2027-01-24","currentSession":"PRE_MARKET",
        "holidayCalendarYear":2027,"tradingHours":[]});
    let next = json!({"coin":"CXMT","market":"CN","tradingDate":"2027-01-20",
        "tradingStartTimestamp":1_800_405_000_000_i64});
    let fee = json!({"makerFeeRate":"0.0002","takerFeeRate":"0.0005","feeTier":1,"stakingTier":2,"makerRebateTier":0});
    let mut keys = json!([{"name":"desk+alpha","type":"standard","publicKey":OWNER,"expiresAt":0,"extraField":"keep"}]);
    let raw_symbols = spot_catalog()["data"].take();

    let cases: &[(&[&str], &str, Value)] = &[
        (
            &["gateway", "status"],
            "/api/v1/status",
            json!("RECOVERING"),
        ),
        (
            &["gateway", "trading-hours", "US", &timestamp_arg],
            &format!("/api/v1/public/trading-hours?market=US&timestamp={timestamp}"),
            hours,
        ),
        (
            &["gateway", "next-trading-day", "CXMT", &timestamp_arg],
            &format!("/api/v1/public/next-trading-day?type=vault&coin=CXMT&timestamp={timestamp}"),
            next,
        ),
        (
            &[
                "public",
                OWNER,
                "fee-rate",
                "--market=perps",
                "--symbol=BTC-USD",
            ],
            &format!("/api/v1/user/{OWNER}/fee-rate?market=perps&symbol=BTC-USD"),
            fee,
        ),
        (
            &["spot", "markets"],
            "/api/v1/spot/markets/symbols",
            raw_symbols.clone(),
        ),
        (
            &[
                "api-key",
                "list",
                "spot",
                OWNER,
                "--account-id=42",
                "--name=desk+alpha",
            ],
            &format!("/api/v1/spot/accounts/{OWNER}/api-keys?accountID=42&name=desk%2Balpha"),
            keys.take(),
        ),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway = format!("http://{}", listener.local_addr().unwrap());
    let routes: Vec<_> = cases
        .iter()
        .map(|(_, route, data)| (route.to_string(), json!({"code":0,"data":data}).to_string()))
        .collect();
    let filtered_symbols = json!({"code":0,"data":raw_symbols}).to_string();
    let mock = std::thread::spawn(move || {
        serve_route(
            &listener,
            "/api/v1/time",
            &json!({"code":0,"timestamp":timestamp}).to_string(),
        );
        serve_route(
            &listener,
            "/api/v1/spot/markets/symbols?symbol=BTC-USD",
            &filtered_symbols,
        );
        for (route, body) in routes {
            serve_route(&listener, &route, &body);
        }
    });
    assert_eq!(run_at(&gateway, &["gateway", "time"]), timestamp);
    assert_eq!(
        run_at(&gateway, &["spot", "markets", "--symbol=BTC-USD"]),
        raw_symbols
    );
    for (args, _, expected) in cases {
        assert_eq!(&run_at(&gateway, args), expected, "{args:?}");
    }
    mock.join().unwrap();
}

#[test]
fn direct_spot_order_previews_keep_the_protection_price_and_cancel_target() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway = format!("http://{}", listener.local_addr().unwrap());
    let mock = std::thread::spawn(move || {
        let catalog = spot_catalog().to_string();
        for _ in 0..3 {
            serve_route(
                &listener,
                "/api/v1/spot/markets/symbols?symbol=BTC-USD",
                &catalog,
            );
        }
    });
    for (size, field, value) in [
        ("--quantity=0.01", "quantity", "0.01"),
        ("--funds=20", "funds", "20"),
    ] {
        let data = run_at(
            &gateway,
            &[
                "spot",
                "order",
                "place",
                "BTC-USD",
                "--account-id=42",
                "--client-id=cli-market",
                "--side=buy",
                "--order-type=market",
                "--price=10000",
                "--time-in-force=ioc",
                size,
                "--direct",
                "--dry-run",
            ],
        );
        assert_eq!(data["action"], "newOrder");
        assert_eq!(data["price"], "10000");
        assert_eq!(data[field], value);
    }
    let cancel: &[&str] = &[
        "order",
        "cancel",
        "BTC-USD",
        "--account-id=42",
        "--order-id=7",
        "--cancel-id=cli-cancel",
        "--direct",
        "--dry-run",
    ];
    let data = run_at(&gateway, &[&["spot"], cancel].concat());
    assert_eq!(data["action"], "cancelOrder");
    assert_eq!(data["order_id"], 7);
    mock.join().unwrap();

    let prefix: &[&str] = &["--format=json", "--gateway-url", OFFLINE, "perps"];
    let output = invoke(&[prefix, cancel].concat());
    assert_eq!(output.status.code(), Some(1));
    let error = json(&output)["error"].take();
    assert_eq!(error["kind"], "invalid_input");
    assert_eq!(
        error["message"],
        "--direct is only supported for Spot orders"
    );
}

#[test]
fn advanced_and_refund_files_have_offline_previews() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("request.json");
    let file = path.to_str().unwrap();
    for (kind, market, action, request) in [
        (
            "credit",
            "perps",
            "updateCredit",
            json!({"accountID":42,"amount":"10"}),
        ),
        (
            "modify-stops",
            "perps",
            "modifyOrders",
            json!({"accountID":42,"orders":[{"symbolID":1,"orderID":7,"stop":{"stopPrice":"100"}}]}),
        ),
        (
            "modify-dcas",
            "spot",
            "modifyOrders",
            json!({"accountID":42,"orders":[{"symbolID":1,"orderID":8,"dca":{"amount":"20"}}]}),
        ),
    ] {
        std::fs::write(&path, request.to_string()).unwrap();
        let data = run_at(
            OFFLINE,
            &[market, "advanced", "action", kind, file, "--dry-run"],
        );
        assert_eq!(data["status"], "preview");
        assert_eq!(data["action"], action);
        assert_eq!(data["parameters"], request);
    }
    let refund = json!({"account":OWNER,"chain":"ETH","token":"USDC","txHash":"0x1234",
        "eventIndex":"7","refundAddress":OWNER,"nonce":"0123456789abcdef0123456789abcdef","expiryTime":"1800350000"});
    std::fs::write(&path, refund.to_string()).unwrap();
    let data = run_at(OFFLINE, &["mirror", "deposit-refund", file, "--dry-run"]);
    assert_eq!(data["status"], "preview");
    assert_eq!(data["network"], "mainnet");
    assert_eq!(data["refund"], refund);
    assert_eq!(
        data["signing_message"],
        format!(
            "SoSoValue Custody Refund v2\naudience: sodex-mirror-server:prod\naccount: {OWNER}\nchain: ETH\ntoken: USDC\ntxHash: 0x1234\nn: 7\nto: {OWNER}\nnonce: 0123456789abcdef0123456789abcdef\nexpiryTime: 1800350000"
        )
    );
}

#[test]
fn api_key_previews_select_the_requested_markets() {
    let register: &[&str] = &[
        "api-key",
        "register",
        OWNER,
        "desk",
        "0x2222222222222222222222222222222222222222",
        "--account-id=42",
        "--dry-run",
    ];
    let mut dual = run_at(OFFLINE, register);
    assert_eq!(dual["status"], "preview");
    assert_eq!(dual["body"]["name"], "desk");
    assert!(dual.get("market").is_none());
    dual["market"] = json!("spot");
    assert_eq!(
        run_at(OFFLINE, &[register, &["--market=spot"]].concat()),
        dual
    );

    let data = run_at(
        OFFLINE,
        &[
            "api-key",
            "revoke",
            "both",
            "desk",
            "--account-id=42",
            "--dry-run",
        ],
    );
    assert_eq!(data["status"], "preview");
    for market in ["spot", "perps"] {
        assert_eq!(data[market]["market"], market);
        assert_eq!(data[market]["account_id"], 42);
        assert_eq!(data[market]["api_key_name"], "desk");
    }
}

#[test]
fn order_get_resolves_the_symbol_and_skips_unrelated_rows() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway = format!("http://{}", listener.local_addr().unwrap());
    let owner = "0x1111111111111111111111111111111111111111";
    let mock = std::thread::spawn(move || {
        let open = format!("/api/v1/perps/accounts/{owner}/orders?accountID=42&symbol=BTC-USD");
        let history = format!(
            "{}&limit=500&includeTwaps=true&includeDcas=true",
            open.replace("orders?", "orders/history?")
        );
        for (path, body) in [
            (
                "/api/v1/perps/markets/symbols?symbol=btc-usd",
                r#"{"code":0,"data":[]}"#,
            ),
            ("/api/v1/perps/markets/symbols", CATALOG),
            (
                open.as_str(),
                r#"{"code":0,"data":{"orders":[{"orderID":7,"symbol":"ETH-USD"}]}}"#,
            ),
            (
                history.as_str(),
                r#"{"code":0,"data":[{"orderID":7,"symbol":"ETH-USD"},{"orderID":7,"symbol":"BtC-UsD"}]}"#,
            ),
            ("/api/v1/perps/markets/symbols?symbol=unknown", CATALOG),
        ] {
            serve_route(&listener, path, body);
        }
    });
    let get = |symbol| {
        invoke(&[
            "--format=json",
            "--gateway-url",
            &gateway,
            "perps",
            "order",
            "get",
            symbol,
            "--owner",
            owner,
            "--account-id",
            "42",
            "--order-id",
            "7",
        ])
    };
    let found = json(&get("btc-usd"));
    assert_eq!(found["data"]["order"]["symbol"], "BtC-UsD", "{found}");
    let missing = json(&get("unknown"));
    assert_eq!(missing["error"]["kind"], "invalid_input");
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unknown perps symbol")
    );
    mock.join().unwrap();
}

#[test]
fn account_history_flags_reach_the_supported_gateway_routes() {
    let owner = "0x1111111111111111111111111111111111111111";
    for (market, kind, path, funds) in [
        (
            "spot",
            "order-history",
            "orders/history",
            "&includeFunds=true",
        ),
        ("perps", "trades", "trades", ""),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let gateway = format!("http://{}", listener.local_addr().unwrap());
        let route = format!(
            "/api/v1/{market}/accounts/{owner}/{path}?includeTwaps=true&includeDcas=false{funds}"
        );
        let mock =
            std::thread::spawn(move || serve_route(&listener, &route, r#"{"code":0,"data":[]}"#));
        let mut args = vec![
            "--format=json",
            "--gateway-url",
            &gateway,
            market,
            "account",
            owner,
            kind,
            "--include-twaps",
            "--include-dcas=false",
        ];
        if market == "spot" {
            args.push("--include-funds");
        }
        let output = invoke(&args);
        assert!(output.status.success(), "{output:?}");
        mock.join().unwrap();
    }
}

#[test]
fn cancel_preview_requires_exact_quantities_and_omits_missing_values() {
    let owner = "0x1111111111111111111111111111111111111111";
    let inexact = "1.00000000000000000000000000001";
    for (total, filled, invalid_key) in [
        (Some("3.75"), "1.25", None),
        (None, "1", None),
        (Some("0"), "1", None),
        (Some("1"), "2", None),
        (Some(inexact), "0", Some("origQty")),
        (None, inexact, Some("executedQty")),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let gateway = format!("http://{}", listener.local_addr().unwrap());
        let mock = std::thread::spawn(move || {
            let mut row = serde_json::json!({"symbol":"BTC-USD","orderID":7,"executedQty":filled,"status":"NEW"});
            if let Some(total) = total {
                row["origQty"] = total.into();
            }
            serve_route(
                &listener,
                "/api/v1/perps/markets/symbols?symbol=BTC-USD",
                CATALOG,
            );
            serve_route(
                &listener,
                &format!("/api/v1/perps/accounts/{owner}/orders?accountID=42&symbol=BTC-USD"),
                &serde_json::json!({"code":0,"data":{"orders":[row]}}).to_string(),
            );
        });
        let output = invoke(&[
            "--format=json",
            "--gateway-url",
            &gateway,
            "perps",
            "order",
            "cancel",
            "BTC-USD",
            "--owner",
            owner,
            "--account-id",
            "42",
            "--order-id",
            "7",
            "--dry-run",
        ]);
        let response = json(&output);
        if let Some(key) = invalid_key {
            assert!(!output.status.success());
            assert_eq!(response["error"]["kind"], "decode_failed");
            assert!(response["error"]["message"].as_str().unwrap().contains(key));
        } else {
            assert!(output.status.success(), "{response}");
            if total == Some("3.75") {
                assert_eq!(response["data"]["quantity_unit"], "BTC");
                assert_eq!(response["data"]["remaining_quantity"], "2.50");
            } else {
                assert!(response["data"].get("remaining_quantity").is_none());
                assert!(response["data"].get("quantity_unit").is_none());
            }
        }
        mock.join().unwrap();
    }
}

#[test]
fn piped_yes_cannot_approve_a_rewards_challenge() {
    let dir = tempfile::tempdir().unwrap();
    let token = dir.path().join("token");
    let keystore = dir.path().join("missing");
    let args = [
        "--format=json",
        "rewards",
        "login",
        "--keystore",
        keystore.to_str().unwrap(),
        "--token-file",
        token.to_str().unwrap(),
    ];
    let (input, mut writer) = std::io::pipe().unwrap();
    writer.write_all(b"yes\n").unwrap();
    drop(writer);
    let output = Command::new(env!("CARGO_BIN_EXE_sodex"))
        .args(args)
        .stdin(input)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = &json(&output)["error"];
    assert_eq!(error["kind"], "invalid_input");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("--accept-challenge")
    );
    assert!(!token.exists());

    let mut automated = args.to_vec();
    automated.push("--accept-challenge");
    let error = &json(&invoke(&automated))["error"];
    assert_eq!(error["kind"], "missing_configuration");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("keystore not found")
    );
}

#[test]
fn mirror_dry_run_labels_the_supplied_digest_as_unverified() {
    let file = tempfile::NamedTempFile::new().unwrap();
    serde_json::to_writer(
        file.as_file(),
        &serde_json::json!({
            "asset":"USDC","chain":"ETH","receiver":"destination","rawAmount":"100",
            "routeType":0,"routeMemo":"","returnToClob":false
        }),
    )
    .unwrap();
    let digest = format!("0x{}", "11".repeat(32));
    let output = invoke(&[
        "--format=json",
        "--rpc-url",
        "http://127.0.0.1:1",
        "mirror",
        "withdraw",
        "0x1111111111111111111111111111111111111111",
        file.path().to_str().unwrap(),
        "--deadline",
        "100",
        "--dry-run",
        "--expected-digest",
        &digest,
    ]);
    let response = json(&output);
    assert!(output.status.success(), "{response}");
    assert_eq!(response["data"]["expected_digest"], digest);
    assert_eq!(response["data"]["digest_verified"], false);
}

#[test]
fn unsupported_read_filters_fail_before_connecting() {
    let invalid = |args: &[&str]| {
        let mut command = vec!["--gateway-url", OFFLINE, "--format=json"];
        command.extend_from_slice(args);
        let output = invoke(&command);
        assert!(!output.status.success(), "{args:?}");
        let error = json(&output)["error"].take();
        assert_eq!(error["kind"], "invalid_input", "{output:?}");
        error
    };
    for (kind, flag) in [
        ("state", "--symbol=BTC"),
        ("fee-rate", "--limit=1"),
        ("fundings", "--include-dcas"),
        ("twap-history", "--symbol=BTC"),
        ("twap-trades", "--start-time=1"),
        ("dca-history", "--end-time=2"),
        ("dca-trades", "--include-twaps=false"),
        ("positions", "--limit=1"),
        ("liquidations", "--include-funds"),
    ] {
        let error = invalid(&["perps", "account", OWNER, kind, flag]);
        let flag = flag.split('=').next().unwrap();
        assert_eq!(error["message"], format!("{kind} does not accept {flag}"));
    }
    let error = invalid(&["perps", "account", OWNER, "trades", "--include-funds=true"]);
    assert_eq!(
        error["message"],
        "--include-funds is only supported for Spot"
    );
    for (kind, flags, flag) in [
        ("fee-rate", &[][..], "--market"),
        (
            "fee-rate",
            &["--market=spot", "--account-id=42"],
            "--account-id",
        ),
        ("fee-rate", &["--market=spot", "--limit=1"], "--limit"),
        ("subaccounts", &["--market=perps"], "--market"),
        ("subaccounts", &["--symbol=BTC-USD"], "--symbol"),
    ] {
        let args: &[&str] = &["public", OWNER, kind];
        let error = invalid(&[args, flags].concat());
        assert!(error["message"].as_str().unwrap().contains(flag), "{error}");
    }
    for kind in ["funds", "markets", "health"] {
        invalid(&["wealth", kind, "--query=x=y"]);
    }
    for kind in ["positions", "pending", "pnl", "tvl"] {
        invalid(&["wealth", "user", OWNER, kind, "--query=x=y"]);
    }
    for index in ["", ".", "..", "a/b", "a?b", "a#b"] {
        invalid(&[
            "wealth",
            "user",
            OWNER,
            "recurring-executions",
            "--plan-index",
            index,
        ]);
    }
    invalid(&[
        "check",
        "trading",
        "perps",
        "--owner",
        OWNER,
        "--account-id=0",
    ]);
    for limit in ["0", "301"] {
        invalid(&["public", OWNER, "builder-daily-chart", "--limit", limit]);
    }
}

#[test]
fn public_chart_and_wealth_execution_queries_preserve_values() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway = format!("http://{}", listener.local_addr().unwrap());
    let owner = "0x1111111111111111111111111111111111111111";
    let index = "000184467440737095516160";
    let mock = std::thread::spawn(move || {
        serve_route(
            &listener,
            &format!("/api/v1/user/{owner}/builder/daily-chart?accountID=42&limit=300"),
            r#"{"code":0,"data":[]}"#,
        );
        serve_route(
            &listener,
            &format!(
                "/api/v1/wealth/users/{owner}/recurring-buys/{index}/executions?dcaAddress={owner}"
            ),
            r#"{"code":0,"data":[]}"#,
        );
        serve_route(
            &listener,
            &format!("/api/v1/perps/accounts/{owner}/state?accountID=42"),
            r#"{"code":0,"data":{"aid":0}}"#,
        );
        serve_route(
            &listener,
            "/api/v1/wealth/health",
            r#"{"code":0,"data":{}}"#,
        );
    });
    let run = |args: &[&str]| {
        let mut command = vec!["--format=json", "--gateway-url", &gateway];
        command.extend_from_slice(args);
        json(&invoke(&command))
    };
    assert_eq!(
        run(&[
            "public",
            owner,
            "builder-daily-chart",
            "--account-id=42",
            "--limit=300"
        ])["data"],
        serde_json::json!([])
    );
    assert_eq!(
        run(&[
            "wealth",
            "user",
            owner,
            "recurring-executions",
            "--plan-index",
            index,
            "--query",
            &format!("dcaAddress={owner}")
        ])["data"],
        serde_json::json!([])
    );
    let missing = run(&[
        "check",
        "trading",
        "perps",
        "--owner",
        owner,
        "--account-id=42",
    ]);
    assert_eq!(missing["error"]["kind"], "invalid_input");
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
    let short = run(&["wealth", "health", "--max-response-bytes=1"]);
    assert!(
        short["error"]["message"]
            .as_str()
            .unwrap()
            .contains("byte limit"),
        "{short}"
    );
    mock.join().unwrap();
}

#[test]
fn rfq_preview_validates_side_owner_and_integer_amount() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("quote.json");
    let owner = "0x1111111111111111111111111111111111111111";
    let request =
        serde_json::json!({"owner": owner, "side":"BuY", "payAmount":"000184467440737095516160"});
    let preview = |body: &Value| {
        std::fs::write(&file, body.to_string()).unwrap();
        json(&invoke(&[
            "--format=json",
            "wealth",
            "rfq",
            "FUND",
            file.to_str().unwrap(),
            "--dry-run",
        ]))
    };
    assert_eq!(preview(&request)["data"]["request"], request);
    assert_eq!(
        preview(&serde_json::json!({}))["error"]["kind"],
        "invalid_input"
    );
    for (key, value) in [
        ("side", "hold"),
        ("owner", "abc"),
        ("payAmount", "0"),
        ("payAmount", "1.2"),
        ("payAmount", "-1"),
        ("payAmount", "1e3"),
    ] {
        let mut invalid = request.clone();
        invalid[key] = value.into();
        assert_eq!(
            preview(&invalid)["error"]["kind"],
            "invalid_input",
            "{invalid}"
        );
    }
}
