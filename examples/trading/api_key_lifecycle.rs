use sodex_sdk::{
    Address, Market, Network,
    trading::{
        TradingClient,
        authorization::{Authorization, BuilderApproval, KeyPolicy, RegisterKey},
        signing::prepare_revoke_key,
    },
};
use std::time::Duration;

#[path = "../common/mod.rs"]
mod common;

use common::arg;

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1).peekable();
    match args.peek().map(String::as_str) {
        Some("trade") => {
            args.next();
            return delegated_trade(args).await;
        }
        Some("revoke") => {
            args.next();
            let owner = arg(&mut args, "owner")?;
            let account = arg(&mut args, "account")?;
            let name: String = arg(&mut args, "key name")?;
            let options = common::WriteOptions::parse(args)?;
            let client = TradingClient::testnet()?;
            let master = if options.submit {
                Some(options.owner(owner)?)
            } else {
                None
            };
            for market in [Market::Spot, Market::Perps] {
                let action = prepare_revoke_key(Network::Testnet, market, account, &name)?;
                println!("{} {}", market.name(), action.preview());
                if let Some(signer) = &master
                    && client
                        .account_api_keys(market, owner, Some(account), None)
                        .await?
                        .iter()
                        .any(|k| k.name == name)
                {
                    client
                        .trader(account, signer)
                        .revoke_api_key(market, &name)
                        .await?;
                }
            }
            if options.submit {
                verify_revoked(&client, owner, account, &name).await?;
            }
            return Ok(());
        }
        _ => {}
    }
    let retain = args.peek().is_some_and(|s| s == "register");
    if retain {
        args.next();
    }
    let owner: Address = arg(&mut args, "owner")?;
    let account_id = arg(&mut args, "account ID")?;
    let name: String = arg(&mut args, "new API key name")?;
    let public_key: Address = arg(&mut args, "API key address")?;
    let expires_at = arg(&mut args, "expiry timestamp in milliseconds")?;
    let policy = match args.next().as_deref() {
        Some("standard") => KeyPolicy::Standard,
        Some("builder") => KeyPolicy::Builder(BuilderApproval {
            id: arg(&mut args, "builder ID")?,
            fee: arg(&mut args, "maximum fee")?,
        }),
        _ => return Err("choose standard or builder".into()),
    };
    let options = common::WriteOptions::parse(args)?;
    let auth = Authorization::Register(RegisterKey {
        account_id,
        name: name.clone(),
        public_key,
        expires_at,
        policy,
    });
    println!("{}", auth.preview(Network::Testnet, owner)?);
    if !options.submit {
        return Ok(());
    }
    let master = options.owner(owner)?;
    let client = TradingClient::testnet()?;
    for market in [Market::Spot, Market::Perps] {
        if client
            .account_api_keys(market, owner, Some(account_id), None)
            .await?
            .iter()
            .any(|key| key.name == name)
        {
            return Err(format!("key {name} already exists in {}", market.name()).into());
        }
    }
    let registration = client.authorize(owner, &auth, &master).await;
    println!("registration={registration:?}");
    let present = |keys: &[sodex_sdk::trading::read_types::AccountApiKey]| {
        keys.iter().any(|key| {
            key.name == name && key.public_key.parse::<Address>().ok() == Some(public_key)
        })
    };
    let markets = [Market::Spot, Market::Perps];
    let mut observed = [false; 2];
    let mut grouped_matches = false;
    let _ = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Ok(keys) = client
                .registered_api_keys(owner, &[("accountID", &account_id.to_string())])
                .await
            {
                grouped_matches = present(&keys.spot) && present(&keys.perps);
            }
            for (index, market) in markets.into_iter().enumerate() {
                if let Ok(keys) = client
                    .account_api_keys(market, owner, Some(account_id), None)
                    .await
                {
                    observed[index] |= present(&keys);
                }
            }
            if observed == [true, true] && grouped_matches {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
    .await;
    println!("registered account views={observed:?} wallet views={grouped_matches}");
    if retain {
        registration?;
        if observed != [true, true] || !grouped_matches {
            return Err(
                "registration not yet observed in both markets; recheck before retrying".into(),
            );
        }
        println!("registration verified; run trade with the API key, then revoke with the owner");
        return Ok(());
    }
    for (market, found) in markets.into_iter().zip(observed) {
        if found {
            let revoke = client
                .trader(account_id, &master)
                .revoke_api_key(market, &name)
                .await;
            println!("{} revoke={revoke:?}", market.name());
        }
    }
    verify_revoked(&client, owner, account_id, &name).await?;
    registration?;
    if observed != [true, true] || !grouped_matches {
        return Err(format!("registration was not observed in both views; recheck {name}").into());
    }
    println!("Registration and revocation verified on both markets");
    Ok(())
}

async fn delegated_trade(mut args: impl Iterator<Item = String>) -> common::Result {
    use common::trading::{is_open, observe};
    use sodex_sdk::trading::trader::{Order, OrderRef, Side};
    let t = common::orders::AccountMarket::parse(&mut args)?;
    let name: String = arg(&mut args, "API key name")?;
    let price = common::decimal_arg(&mut args, "post-only buy price")?;
    let qty = common::decimal_arg(&mut args, "quantity")?;
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let instrument = client.instrument(t.market, &t.symbol).await?;
    let id = format!("agent-{}", common::millis()?);
    let order = Order::post_only(Side::Buy, price, qty).client_id(&id);
    println!(
        "owner={} client={id} key={name} {}",
        t.owner,
        order.prepare(t.account, &instrument)?.preview()
    );
    if !options.submit {
        return Ok(());
    }
    let agent = options.signer("SODEX_API_PRIVATE_KEY")?;
    if !client
        .account_api_keys(t.market, t.owner, Some(t.account), None)
        .await?
        .iter()
        .any(|k| k.name == name && k.public_key.parse::<Address>().ok() == Some(agent.address()))
    {
        return Err("registered key does not match signer".into());
    }
    let trader = client
        .trader_with_api_key(t.account, &agent, &name)
        .market(t.market);
    if let Err(e) = trader.place_order(&instrument, order).await
        && e.kind != sodex_sdk::ErrorKind::SubmissionUnknown
    {
        return Err(e.into());
    }
    let order = observe(&trader, t.owner, &instrument, &id, false).await?;
    if is_open(&order) {
        if let Err(e) = trader
            .cancel_order(&instrument, OrderRef::client_id(&id))
            .await
            && e.kind != sodex_sdk::ErrorKind::SubmissionUnknown
        {
            return Err(e.into());
        }
        println!(
            "final={:?}",
            observe(&trader, t.owner, &instrument, &id, true).await?
        );
    } else {
        println!("final={order:?}");
    }
    Ok(())
}

async fn verify_revoked(
    client: &TradingClient,
    owner: Address,
    account_id: u64,
    name: &str,
) -> common::Result {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let after = client
                .registered_api_keys(owner, &[("accountID", &account_id.to_string())])
                .await?;
            let mut found = false;
            for (market, wallet_keys) in [(Market::Spot, after.spot), (Market::Perps, after.perps)]
            {
                let keys = client
                    .account_api_keys(market, owner, Some(account_id), None)
                    .await?;
                found |= keys.iter().chain(&wallet_keys).any(|key| key.name == name);
            }
            if !found {
                return Ok::<_, sodex_sdk::Error>(());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
    .await
    .map_err(|_| format!("{name} is still visible; recheck both markets and revoke it"))??;
    Ok(())
}
