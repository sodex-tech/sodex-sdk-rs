#[path = "../common/mod.rs"]
mod common;

use common::arg;
use sodex_sdk::{
    Address, Network,
    trading::{
        TradingClient,
        authorization::{Authorization, BuilderApproval},
    },
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    if std::env::args().nth(1).as_deref() == Some("check") {
        args.next();
        let mut args = args.peekable();
        let client = if args.peek().is_some_and(|s| s == "--mainnet") {
            args.next();
            TradingClient::mainnet()?
        } else {
            TradingClient::testnet()?
        };
        let owner = arg(&mut args, "owner")?;
        let id: u64 = arg(&mut args, "builder ID")?;
        if args.next().is_some() {
            return Err("usage: check [--mainnet] <owner> <builder-id>".into());
        }
        let approvals = client.builders(owner).await?;
        for (market, rows) in [("spot", approvals.spot), ("perps", approvals.perps)] {
            match rows.iter().find(|r| r.builder_id == id) {
                Some(r) => println!("{market}: approved cap={} tenths of a bp", r.fee_rate),
                None => println!("{market}: no approval observed"),
            }
        }
        return Ok(());
    }
    let owner: Address = arg(&mut args, "owner")?;
    let account_id = arg(&mut args, "account ID")?;
    let id = arg(&mut args, "builder account ID")?;
    let fee = arg(&mut args, "maximum fee in tenths of a bp")?;
    let options = common::WriteOptions::parse(args)?;
    let authorization = Authorization::Builder {
        account_id,
        approval: BuilderApproval { id, fee },
    };
    println!(
        "{}\nmaximum={} bp",
        authorization.preview(Network::Testnet, owner)?,
        sodex_sdk::Decimal::new(fee.try_into()?, 1)
    );
    if !options.submit {
        return Ok(());
    }
    let client = TradingClient::testnet()?;
    let submission = client
        .authorize(owner, &authorization, &options.signer("SODEX_PRIVATE_KEY")?)
        .await;
    println!("authorization={submission:?}");
    let mut caps = [None, None];
    let verified = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        loop {
            let approvals = client.builders(owner).await?;
            caps = [approvals.spot, approvals.perps].map(|values| {
                values
                    .into_iter()
                    .find(|approval| approval.builder_id == id)
                    .map(|approval| approval.fee_rate)
            });
            if caps.iter().all(|cap| cap.unwrap_or(0) == fee) {
                return Ok::<_, sodex_sdk::Error>(());
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    })
    .await;
    println!(
        "builder={id} spot cap={:?} perps cap={:?}",
        caps[0], caps[1]
    );
    submission?;
    verified.map_err(|_| "the requested cap was not observed in both markets")??;
    Ok(())
}
