use serde_json::Value;
use std::process::{Command, Output};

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
    ]);
    assert!(output.status.success(), "{:?}", output);
    let response = json(&output);
    assert_eq!(response["data"]["status"], "preview");
    assert_eq!(response["data"]["network"], "mainnet");
    assert_eq!(response["data"]["source"], "evm");
    assert_eq!(response["data"]["destination"], "perps");
    assert_eq!(response["data"]["raw_amount"], "1000");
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

#[cfg(unix)]
#[test]
fn named_wallets_share_the_foundry_directory_without_overwriting() {
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_sodex"))
            .env("HOME", home.path())
            .env("SODEX_RPC_URL", "unconfigured")
            .args(["--format", "json", "wallet"])
            .args(args)
            .output()
            .unwrap()
    };
    let output = run(&["list"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["data"], serde_json::json!([]));

    let path = home.path().join(".foundry/keystores/desk");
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
