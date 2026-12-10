#[path = "../common/mod.rs"]
mod common;

use alloy::{network::EthereumWallet, sol, sol_types::SolCall};
use sodex_sdk::{
    Address, Decimal, Network, NetworkConfig, U256,
    evm::{AlloyProvider, CLOB_GATEWAY, ContractCall, EvmClient, trading_deposit},
    trading::TradingClient,
};

sol! { function approve(address spender, uint256 amount) returns (bool); }

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let market = common::market(&mut args)?;
    let owner: Address = common::arg(&mut args, "owner")?;
    let coin: String = common::arg(&mut args, "trading coin")?;
    let token: Address = common::arg(&mut args, "ERC-20 token address")?;
    let raw: U256 = common::arg(&mut args, "amount in raw token units")?;
    let options = common::WriteOptions::parse(args)?;
    let evm = EvmClient::new(NetworkConfig::new(Network::Testnet))?;
    evm.check_chain_id().await?;
    let client = TradingClient::testnet()?;
    let coin_id = client
        .transfer_coins(market)
        .await?
        .into_iter()
        .find(|c| c.name == coin)
        .ok_or("unknown Trading coin")?
        .id;
    let asset = evm.deposit_asset(coin_id, token).await?;
    let account = accounts(&client, owner).await?;
    let decimals = if token.is_zero() {
        18
    } else {
        evm.decimals(token).await?
    };
    let amount = Decimal::try_from_i128_with_scale(raw.try_into()?, decimals.into())?;
    let before = match account.as_ref().map(|a| a.primary_account_id) {
        Some(id) => common::settlement::trading_balance(&client, market, owner, id, &coin).await?,
        None => Decimal::ZERO,
    };
    let fee = evm.deposit_activation_fee(owner, asset).await?;
    let quoted_net = raw
        .checked_sub(fee)
        .filter(|n| !n.is_zero())
        .ok_or("deposit must exceed the activation fee")?;
    println!("gross={amount} {coin} activation_fee_raw={fee} estimated_net_raw={quoted_net}");
    let (balance, allowance) = if token.is_zero() {
        (evm.provider().get_balance(owner).await?, None)
    } else {
        (
            evm.token_balance(token, owner).await?,
            Some(evm.allowance(token, owner, CLOB_GATEWAY).await?),
        )
    };
    let call = trading_deposit(owner, token, raw, market)?;
    println!(
        "account={account:?} balance={balance} allowance={allowance:?} decimals={decimals} trading_before={before}"
    );
    println!("deposit={}", serde_json::to_string_pretty(&call)?);
    if balance < raw {
        return Err("insufficient asset balance".into());
    }
    let wallet = if options.submit {
        let signer = options.signer("SODEX_PRIVATE_KEY")?;
        if signer.address() != owner {
            return Err("use the owner's testnet wallet".into());
        }
        Some(EthereumWallet::from(signer))
    } else {
        None
    };
    if allowance.is_some_and(|value| value < raw) {
        let approval = ContractCall {
            from: Some(owner),
            to: token,
            data: approveCall {
                spender: CLOB_GATEWAY,
                amount: raw,
            }
            .abi_encode()
            .into(),
            value: U256::ZERO,
        };
        println!(
            "approval={} gas_estimate={}",
            serde_json::to_string(&approval)?,
            evm.estimate_gas(&approval).await?
        );
        if let Some(wallet) = &wallet {
            let hash = evm.send_call(&approval, wallet.clone()).await?;
            common::chain::receipt(&evm, hash).await?;
        } else {
            println!("Deposit simulation needs the displayed allowance first");
            return Ok(());
        }
    }
    println!(
        "deposit simulation={} gas_estimate={}",
        evm.call(&call).await?,
        evm.estimate_gas(&call).await?
    );
    if let Some(wallet) = wallet {
        let hash = evm.send_call(&call, wallet).await?;
        let receipt = common::chain::receipt(&evm, hash).await?;
        let account = tokio::time::timeout(std::time::Duration::from_secs(45), async {
            loop {
                if let Some(id) = accounts(&client, owner).await? {
                    return Ok::<_, Box<dyn std::error::Error>>(id);
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        })
        .await
        .map_err(|_| format!("trading account pending; check deposit {hash}"))??;
        let net = deposit_net(receipt.logs(), account.user_id, asset, market)?;
        let credit = Decimal::try_from_i128_with_scale(net.try_into()?, decimals.into())?;
        let expected = before.checked_add(credit).ok_or("balance overflow")?;
        println!("mined_net={credit} {coin}");
        let after = common::settlement::wait_for_trading_credit(
            &client,
            market,
            owner,
            account.primary_account_id,
            &coin,
            expected,
        )
        .await
        .map_err(|error| format!("{error}; check deposit hash {hash}"))?;
        println!("destination_balance={after}");
    }
    Ok(())
}

async fn accounts(
    client: &TradingClient,
    owner: Address,
) -> common::Result<Option<sodex_sdk::trading::read_types::UserSubaccounts>> {
    match client.subaccounts(owner).await {
        Ok(a) => Ok(Some(a)),
        Err(e)
            if e.kind == sodex_sdk::ErrorKind::BusinessRejected
                && e.message.ends_with(": user not found") =>
        {
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}

fn deposit_net(
    logs: &[alloy::rpc::types::Log],
    user_id: u64,
    asset: Address,
    market: sodex_sdk::Market,
) -> common::Result<U256> {
    let destination = U256::from(u8::from(market == sodex_sdk::Market::Perps));
    let mut amounts = logs
        .iter()
        .filter(|log| log.address() == CLOB_GATEWAY)
        .filter_map(|log| {
            log.log_decode_validate::<sodex_sdk::evm::IClobGateway::Deposit>()
                .ok()
        })
        .map(|log| log.inner.data)
        .filter(|e| {
            e.userId == U256::from(user_id) && e.asset == asset && e.destination == destination
        })
        .map(|e| e.amount);
    match (amounts.next(), amounts.next()) {
        (Some(amount), None) if !amount.is_zero() => Ok(amount),
        _ => Err("deposit receipt needs exactly one matching positive Deposit event".into()),
    }
}

#[test]
fn mined_credit_uses_only_the_matching_gateway_deposit() {
    use alloy::{rpc::types::Log, sol_types::SolEvent};
    use sodex_sdk::{Market, evm::IClobGateway::Deposit};
    let asset = Address::repeat_byte(3);
    let event = |address, user, token, destination, net| Log {
        inner: alloy::primitives::Log {
            address,
            data: Deposit {
                userId: U256::from(user),
                asset: token,
                destination: U256::from(destination),
                amount: U256::from(net),
            }
            .encode_log_data(),
        },
        ..Default::default()
    };
    let mut logs = vec![
        event(asset, 5, asset, 1, 100),
        event(CLOB_GATEWAY, 4, asset, 1, 100),
        event(CLOB_GATEWAY, 5, Address::ZERO, 1, 100),
        event(CLOB_GATEWAY, 5, asset, 0, 100),
    ];
    assert!(deposit_net(&logs, 5, asset, Market::Perps).is_err());
    logs.push(event(CLOB_GATEWAY, 5, asset, 1, 87));
    assert_eq!(
        deposit_net(&logs, 5, asset, Market::Perps).unwrap(),
        U256::from(87)
    );
    logs.push(logs.last().unwrap().clone());
    assert!(deposit_net(&logs, 5, asset, Market::Perps).is_err());
}

// Verify CLOB gateway token-registry validation and account activation fee quoting across RPC success, revert, and transport error paths.
#[tokio::test]
async fn token_registry_and_activation_follow_clob_gateway() {
    use alloy::{
        providers::ProviderBuilder,
        rpc::json_rpc::ErrorPayload,
        sol_types::{SolError, SolValue},
        transports::mock::Asserter,
    };
    use sodex_sdk::evm::IClobGateway;
    let responses = Asserter::new();
    let evm = EvmClient::with_provider(
        NetworkConfig::new(Network::Testnet),
        ProviderBuilder::new().connect_mocked_client(responses.clone()),
    );
    let token = Address::repeat_byte(3);
    let wrapped = Address::repeat_byte(5);
    for (registered, supplied, valid) in [
        (token, token, true),
        (token, wrapped, false),
        (wrapped, wrapped, true),
        (wrapped, Address::ZERO, true),
        (token, Address::ZERO, false),
        (Address::ZERO, Address::ZERO, false),
    ] {
        responses.push_success(&registered.into_word());
        if supplied.is_zero() {
            responses.push_success(&wrapped.into_word());
        }
        assert_eq!(
            evm.deposit_asset(7, supplied).await.ok(),
            valid.then_some(registered)
        );
    }
    let owner = Address::repeat_byte(9);
    let boolean = |b: bool| responses.push_success(&alloy::primitives::Bytes::from(b.abi_encode()));
    let number = |n: u64| {
        responses.push_success(&alloy::primitives::Bytes::from(U256::from(n).abi_encode()))
    };
    boolean(false);
    assert_eq!(
        evm.deposit_activation_fee(owner, token).await.unwrap(),
        U256::ZERO
    );
    boolean(true);
    boolean(true);
    assert_eq!(
        evm.deposit_activation_fee(owner, token).await.unwrap(),
        U256::ZERO
    );
    boolean(true);
    boolean(false);
    number(7);
    assert_eq!(
        evm.deposit_activation_fee(owner, token).await.unwrap(),
        U256::ZERO
    );
    for fee in [0, 53] {
        boolean(true);
        boolean(false);
        let revert: ErrorPayload = serde_json::from_str(&format!(
            r#"{{"code":3,"message":"execution reverted","data":"{}"}}"#,
            alloy::primitives::hex::encode_prefixed(IClobGateway::ErrorUserNotFound::SELECTOR)
        ))
        .unwrap();
        responses.push_failure(revert);
        number(fee);
        assert_eq!(
            evm.deposit_activation_fee(owner, token).await.ok(),
            (fee != 0).then_some(U256::from(fee))
        );
    }
    boolean(true);
    boolean(false);
    responses.push_failure_msg("upstream unavailable");
    assert!(evm.deposit_activation_fee(owner, token).await.is_err());
}
