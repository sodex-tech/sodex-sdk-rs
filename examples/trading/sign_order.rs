#[path = "../common/mod.rs"]
mod common;

use alloy::{primitives::Signature, signers::local::PrivateKeySigner};
use sodex_sdk::{
    Market, Network,
    trading::{
        signing::{OrderKind, OrderRequest, Side, TimeInForce},
        types::Symbol,
    },
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let symbol: Symbol = serde_json::from_str(include_str!("../../tests/fixtures/symbol.json"))?;
    let mut args = std::env::args().skip(1);
    let signer = match args.next().as_deref() {
        None => PrivateKeySigner::random(),
        Some("--keystore") => {
            let name = args.next().ok_or("missing Foundry keystore name")?;
            if args.next().is_some() {
                return Err("unexpected signing arguments".into());
            }
            common::unlock_keystore(&name)?
        }
        _ => return Err("use sign_order [--keystore NAME]".into()),
    };
    let action = OrderRequest {
        account_id: 42,
        client_order_id: "offline-example".into(),
        side: Side::Buy,
        order: OrderKind::Limit {
            price: 50000.into(),
            quantity: "0.001".parse()?,
            time_in_force: TimeInForce::PostOnly,
        },
        reduce_only: false,
    }
    .prepare(Network::Testnet, Market::Perps, &symbol)?;
    let nonce = 1; // Fixed for this offline demonstration only.
    let digest = action.digest(nonce);
    let encoded = action.sign(&signer, nonce).await?;
    let signature: Signature = encoded
        .strip_prefix("0x01")
        .ok_or("unexpected signature encoding")?
        .parse()?;
    assert_eq!(
        signature.recover_address_from_prehash(&digest)?,
        signer.address()
    );
    println!(
        "{}\nreference={} signer={} digest={digest}",
        action.preview(),
        action.reference(),
        signer.address()
    );
    Ok(())
}
