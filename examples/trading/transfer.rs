use sodex_sdk::{
    Address, Decimal, Market, Network, NetworkConfig, U256,
    evm::{AlloyProvider, EvmClient},
    trading::{
        TradingClient,
        transfer::{Transfer, TransferRoute},
    },
};
use std::time::Duration;

#[path = "../common/mod.rs"]
mod common;

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let (route, destination) = match args.next().as_deref() {
        Some("spot-to-perps") => (TransferRoute::SpotToPerps, Some(Market::Perps)),
        Some("perps-to-spot") => (TransferRoute::PerpsToSpot, Some(Market::Spot)),
        Some("spot-to-evm") => (TransferRoute::SpotToEvm, None),
        _ => return Err("choose spot-to-perps, perps-to-spot, or spot-to-evm".into()),
    };
    let owner: Address = common::arg(&mut args, "owner")?;
    let coin: String = common::arg(&mut args, "coin")?;
    let amount: Decimal = common::decimal_arg(&mut args, "amount")?;
    let token: Option<Address> = if destination.is_none() {
        Some(common::arg(
            &mut args,
            "destination ValueChain token address or zero for native",
        )?)
    } else {
        None
    };
    let options = common::WriteOptions::parse(args)?;
    let client = TradingClient::testnet()?;
    let account = client.subaccounts(owner).await?.primary_account_id;
    let asset = client
        .transfer_coins(route.market())
        .await?
        .into_iter()
        .find(|item| item.name == coin)
        .ok_or("coin is not available in source market")?;
    let destination_wallet = if let Some(token) = token {
        let evm = EvmClient::new(NetworkConfig::new(Network::Testnet))?;
        evm.check_chain_id().await?;
        common::chain::verify_withdrawal(&evm, asset.id, token).await?;
        Some((evm, token))
    } else {
        None
    };
    let id = common::millis()?;
    let action = Transfer {
        id,
        from_account_id: account,
        coin: asset.clone(),
        amount,
        route,
    }
    .prepare(Network::Testnet)?;
    println!("{}", action.preview());
    if !options.submit {
        return Ok(());
    }
    let signer = options.signer("SODEX_PRIVATE_KEY")?;
    if signer.address() != owner {
        return Err("use the owner's testnet wallet".into());
    }
    if let Some(market) = destination {
        let before =
            common::settlement::trading_balance(&client, market, owner, account, &coin).await?;
        let expected = before
            .checked_add(amount)
            .ok_or("destination balance would overflow")?;
        println!("starting destination balance={before}");
        println!(
            "{:?}",
            client
                .trader(account, &signer)
                .transfer(id, asset, amount, route)
                .await?
        );
        let after = common::settlement::wait_for_trading_credit(
            &client, market, owner, account, &coin, expected,
        )
        .await
        .map_err(|error| format!("{error}; transfer reference {}", action.reference()))?;
        println!("destination balance={after}");
    } else if let Some((evm, token)) = destination_wallet {
        let balance = || async {
            if token.is_zero() {
                Ok(evm.provider().get_balance(owner).await?)
            } else {
                evm.token_balance(token, owner).await
            }
        };
        let decimals = if token.is_zero() {
            18
        } else {
            evm.decimals(token).await?
        };
        let mut scaled = amount;
        scaled.rescale(decimals.into());
        if scaled.scale() != u32::from(decimals) || scaled != amount {
            return Err("amount does not fit destination token precision".into());
        }
        let raw = U256::from(u128::try_from(scaled.mantissa())?);
        let before = balance().await?;
        let expected = before
            .checked_add(raw)
            .ok_or("destination balance would overflow")?;
        println!("starting destination raw balance={before}");
        println!(
            "{:?}",
            client
                .trader(account, &signer)
                .transfer(id, asset, amount, route)
                .await?
        );
        let after = tokio::time::timeout(Duration::from_secs(45), async {
            loop {
                let current = balance().await?;
                if current >= expected {
                    return Ok::<_, sodex_sdk::Error>(current);
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        })
        .await
        .map_err(|_| {
            format!(
                "destination credit not observed; transfer reference {}",
                action.reference()
            )
        })??;
        println!("destination raw balance={after}");
    }
    Ok(())
}
