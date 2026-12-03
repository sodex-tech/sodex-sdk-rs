use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Command, Output},
};

fn invoke(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sodex"))
        .env_remove("SODEX_GATEWAY_URL")
        .env_remove("SODEX_RPC_URL")
        .env_remove("SODEX_WS_URL")
        .args(args)
        .output()
        .unwrap()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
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
        let output = invoke(&[
            "--format=json",
            "--gateway-url",
            &gateway,
            market,
            "account",
            owner,
            kind,
            "--include-twaps",
            "--include-dcas=false",
            "--include-funds",
        ]);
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
    const OWNER: &str = "0x1111111111111111111111111111111111111111";
    let invalid = |args: &[&str]| {
        let mut command = vec!["--gateway-url", "http://127.0.0.1:1", "--format=json"];
        command.extend_from_slice(args);
        let output = invoke(&command);
        assert!(!output.status.success(), "{args:?}");
        assert_eq!(
            json(&output)["error"]["kind"],
            "invalid_input",
            "{output:?}"
        );
    };
    for (kind, flag) in [
        ("twap-history", "--symbol=BTC"),
        ("twap-trades", "--start-time=1"),
        ("dca-history", "--end-time=2"),
        ("dca-trades", "--include-twaps=false"),
        ("positions", "--limit=1"),
        ("liquidations", "--include-funds"),
    ] {
        invalid(&["perps", "account", OWNER, kind, flag]);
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
