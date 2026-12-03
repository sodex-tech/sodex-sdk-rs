use alloy::signers::local::PrivateKeySigner;
use serde::{Deserialize, Serialize};
use sodex_sdk::{
    Address, Decimal, ErrorKind, Market, Network, NetworkConfig, U256,
    evm::{AlloyProvider, EvmClient},
    trading::{
        TradingClient,
        trader::{Instrument, Order, OrderRef as OrderReference, Side},
        transfer::{Transfer, TransferRoute},
    },
};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

#[path = "../common/mod.rs"]
mod common;

use common::orders::{AccountMarket, report};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "stage")]
enum Record {
    Buy {
        owner: Address,
        account: u64,
        symbol: String,
        token: Address,
        client_id: String,
        submitted_at: u64,
    },
    Transfer {
        id: u64,
        before: U256,
        expected: U256,
    },
    TransferAccepted {
        id: u64,
    },
    TransferRejected {
        id: u64,
        reason: String,
    },
    TransferUnknown {
        id: u64,
        reason: String,
    },
    // Legacy journals used a balance increase as settlement evidence.
    Credited,
}

fn append(file: &mut File, row: &Record) -> common::Result {
    let mut bytes = serde_json::to_vec(row)?;
    bytes.push(b'\n');
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}

async fn balance(evm: &EvmClient, owner: Address, token: Address) -> common::Result<U256> {
    Ok(if token.is_zero() {
        evm.provider().get_balance(owner).await?
    } else {
        evm.token_balance(token, owner).await?
    })
}

fn raw_units(amount: Decimal, decimals: u8) -> common::Result<U256> {
    let mut scaled = amount;
    scaled.rescale(decimals.into());
    if scaled != amount || scaled.scale() != u32::from(decimals) {
        return Err("amount cannot be represented in token units".into());
    }
    Ok(U256::from(u128::try_from(scaled.mantissa())?))
}

async fn verified_market(
    client: &TradingClient,
    evm: &EvmClient,
    symbol: &str,
    token: Address,
) -> common::Result<Instrument> {
    let market = client.instrument(Market::Spot, symbol).await?;
    let coin_id = market.symbol().base_coin_id.ok_or("missing base coin ID")?;
    common::chain::verify_withdrawal(evm, coin_id, token).await?;
    Ok(market)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    let mut args = std::env::args().skip(1);
    let mode = args.next().ok_or("choose start or resume")?;
    let path: String = common::arg(&mut args, "journal path")?;
    let client = TradingClient::testnet()?;
    let evm = EvmClient::new(NetworkConfig::new(Network::Testnet))?;
    let (mut file, rows, options, mut signer) = match mode.as_str() {
        "start" => {
            let owner = common::arg(&mut args, "owner")?;
            let account = common::arg(&mut args, "account ID")?;
            let symbol: String = common::arg(&mut args, "spot symbol")?;
            let token = common::arg(&mut args, "ValueChain base asset token, zero for native")?;
            let quantity = common::decimal_arg(&mut args, "base quantity")?;
            let price = common::decimal_arg(&mut args, "maximum buy price")?;
            let options = common::WriteOptions::parse(args)?;
            let client_id = format!("buy-{}", common::millis()?);
            evm.check_chain_id().await?;
            let market = verified_market(&client, &evm, &symbol, token).await?;
            let order = Order::ioc(Side::Buy, price, quantity).client_id(&client_id);
            println!(
                "IOC buy={} journal={path}",
                order.prepare(account, &market)?.preview()
            );
            if !options.submit {
                return Ok(());
            }
            let signer = options.owner(owner)?;
            let mut file = OpenOptions::new()
                .create_new(true)
                .append(true)
                .read(true)
                .open(&path)?;
            file.try_lock()?;
            let row = Record::Buy {
                owner,
                account,
                symbol,
                token,
                client_id,
                submitted_at: common::millis()?,
            };
            append(&mut file, &row)?;
            if let Err(e) = client
                .trader(account, &signer)
                .spot()
                .place_order(&market, order)
                .await
                && e.kind != ErrorKind::SubmissionUnknown
            {
                return Err(e.into());
            }
            (file, vec![row], options, Some(signer))
        }
        "resume" => {
            let options = common::WriteOptions::parse(args)?;
            evm.check_chain_id().await?;
            let mut file = OpenOptions::new()
                .read(true)
                .append(true)
                .open(Path::new(&path))?;
            file.try_lock()?;
            let mut data = String::new();
            file.read_to_string(&mut data)?;
            let rows = data
                .lines()
                .map(serde_json::from_str)
                .collect::<Result<Vec<Record>, _>>()?;
            (file, rows, options, None)
        }
        _ => return Err("choose start or resume".into()),
    };
    let Some(Record::Buy {
        owner,
        account,
        symbol,
        token,
        client_id,
        submitted_at,
    }) = rows.first()
    else {
        return Err("invalid buy journal".into());
    };
    if let Some(transfer) = transfer_state(&rows)? {
        let current = balance(&evm, *owner, *token).await?;
        return transfer.report(current);
    }
    let market = verified_market(&client, &evm, symbol, *token).await?;
    let t = AccountMarket {
        owner: *owner,
        account: *account,
        symbol: symbol.clone(),
        market: Market::Spot,
    };
    let reference = OrderReference::ClientId(client_id.clone());
    // IOC execution belongs to the submission window even if this journal is reopened days later.
    let start = Some(submitted_at.saturating_sub(60_000));
    let end = Some(submitted_at.saturating_add(300_000));
    let settled = async {
        loop {
            let facts = report(&client, &t, &reference, start, end).await?;
            if facts.complete()
                && facts.order.as_ref().is_some_and(|o| {
                    matches!(
                        o.status.as_str(),
                        "FILLED" | "CANCELED" | "EXPIRED" | "REJECTED"
                    )
                })
            {
                return Ok::<_, Box<dyn std::error::Error>>(facts);
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    };
    let facts = tokio::time::timeout(std::time::Duration::from_secs(20), settled)
        .await
        .map_err(|_| format!("buy {client_id} or fills not yet confirmed; resume {path}"))??;
    facts.print();
    let order = facts.order.as_ref().ok_or("missing reconciled order")?;
    if order.executed_qty.is_zero() {
        println!("no fill to transfer");
        return Ok(());
    }
    let coin = client
        .transfer_coins(Market::Spot)
        .await?
        .into_iter()
        .find(|c| Some(c.id) == market.symbol().base_coin_id)
        .ok_or("base coin not transferable")?;
    let fees: Decimal = facts
        .fills
        .iter()
        .filter(|f| f.fee_coin == coin.name)
        .map(|f| f.fee)
        .sum();
    let available = client
        .spot_balances(*owner, &t.query())
        .await?
        .balances
        .into_iter()
        .find(|b| b.id == coin.id)
        .map(|b| b.total - b.locked)
        .unwrap_or_default();
    let decimals = if token.is_zero() {
        18
    } else {
        evm.decimals(*token).await?
    };
    let net = order.executed_qty - fees;
    let amount = transferable(net, available, coin.precision.min(u32::from(decimals)))?;
    let id = common::millis()?;
    let transfer = Transfer {
        id,
        from_account_id: *account,
        coin: coin.clone(),
        amount,
        route: TransferRoute::SpotToEvm,
    }
    .prepare(Network::Testnet)?;
    println!(
        "net={net} available={available} transfer={amount} remainder={} {}",
        net - amount,
        transfer.preview()
    );
    if !options.submit {
        return Ok(());
    }
    let signer: PrivateKeySigner = match signer.take() {
        Some(s) => s,
        None => options.owner(*owner)?,
    };
    let before = balance(&evm, *owner, *token).await?;
    let expected = before
        .checked_add(raw_units(amount, decimals)?)
        .ok_or("balance overflow")?;
    append(
        &mut file,
        &Record::Transfer {
            id,
            before,
            expected,
        },
    )?;
    println!("transfer={id}; inspect the same journal after any interruption");
    match client
        .trader(*account, &signer)
        .transfer(id, coin, amount, TransferRoute::SpotToEvm)
        .await
    {
        Ok(_) => append(&mut file, &Record::TransferAccepted { id })?,
        Err(error) => {
            let reason = error.to_string();
            let record = if error.kind == ErrorKind::SubmissionUnknown {
                Record::TransferUnknown { id, reason }
            } else {
                Record::TransferRejected { id, reason }
            };
            append(&mut file, &record)?;
            return Err(error.into());
        }
    }
    let mut current = balance(&evm, *owner, *token).await?;
    for _ in 0..30 {
        if current >= expected {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        current = balance(&evm, *owner, *token).await?;
    }
    TransferProgress {
        id,
        before,
        expected,
        submission: Dispatch::Accepted,
    }
    .report(current)
}

// An intent may survive a crash on either side of dispatch. Only a response from
// this submission establishes acceptance. A Withdraw log contains no Trading request ID.
fn transfer_state(rows: &[Record]) -> common::Result<Option<TransferProgress<'_>>> {
    let [Record::Buy { .. }, tail @ ..] = rows else {
        return Err("invalid buy journal".into());
    };
    if tail.is_empty() {
        return Ok(None);
    }
    let [
        Record::Transfer {
            id,
            before,
            expected,
        },
        outcome @ ..,
    ] = tail
    else {
        return Err("invalid transfer journal".into());
    };
    let submission = match outcome {
        [] => Dispatch::Unknown("journal contains only the intent"),
        [Record::Credited] => {
            Dispatch::Unknown("legacy journal records only a balance observation")
        }
        [Record::TransferAccepted { id: reference }] if reference == id => Dispatch::Accepted,
        [
            Record::TransferRejected {
                id: reference,
                reason,
            },
        ] if reference == id => {
            return Err(format!("transfer {id} submission failed: {reason}").into());
        }
        [
            Record::TransferUnknown {
                id: reference,
                reason,
            },
        ] if reference == id => Dispatch::Unknown(reason),
        _ => return Err("invalid transfer outcome or mismatched reference".into()),
    };
    Ok(Some(TransferProgress {
        id: *id,
        before: *before,
        expected: *expected,
        submission,
    }))
}

#[derive(Debug)]
enum Dispatch<'a> {
    Accepted,
    Unknown(&'a str),
}

#[derive(Debug)]
struct TransferProgress<'a> {
    id: u64,
    before: U256,
    expected: U256,
    submission: Dispatch<'a>,
}

impl TransferProgress<'_> {
    fn report(&self, current: U256) -> common::Result {
        println!(
            "transfer={} balance_before={} target={} observed={current}",
            self.id, self.before, self.expected
        );
        match self.submission {
            Dispatch::Accepted if current >= self.expected => {
                println!("submission accepted and balance target observed; destination settlement cannot be attributed to this request ID");
                Ok(())
            }
            Dispatch::Accepted => Err(format!("transfer {} accepted; destination balance target pending", self.id).into()),
            Dispatch::Unknown(reason) => Err(format!("transfer {} dispatch unconfirmed: {reason}; reconcile the original reference before any further submission", self.id).into()),
        }
    }
}

fn transferable(net: Decimal, available: Decimal, precision: u32) -> common::Result<Decimal> {
    let amount = net.min(available).trunc_with_scale(precision);
    if amount <= Decimal::ZERO {
        return Err("no transferable net fill".into());
    }
    Ok(amount)
}

#[test]
fn net_fill_is_capped_by_available_and_keeps_dust() {
    let net = Decimal::new(9999, 4);
    assert_eq!(
        transferable(net, Decimal::ONE, 3).unwrap(),
        Decimal::new(999, 3)
    );
    assert_eq!(
        transferable(net, Decimal::new(4567, 4), 3).unwrap(),
        Decimal::new(456, 3)
    );
    assert!(transferable(net, Decimal::new(1, 5), 3).is_err());
}

#[tokio::test]
async fn destination_must_match_the_registered_withdrawal_asset() {
    use alloy::{providers::ProviderBuilder, transports::mock::Asserter};

    let responses = Asserter::new();
    let evm = EvmClient::with_provider(
        NetworkConfig::new(Network::Testnet),
        ProviderBuilder::new().connect_mocked_client(responses.clone()),
    );
    let token = Address::repeat_byte(3);
    let wrapped = Address::repeat_byte(0x50);
    for (registered, supplied, valid) in [
        (token, Address::ZERO, false),
        (token, Address::repeat_byte(4), false),
        (token, token, true),
        (wrapped, Address::ZERO, true),
        (wrapped, wrapped, false),
        (Address::ZERO, Address::ZERO, false),
    ] {
        responses.push_success(&registered.into_word());
        if !registered.is_zero() {
            responses.push_success(&wrapped.into_word());
        }
        assert_eq!(
            common::chain::verify_withdrawal(&evm, 1, supplied)
                .await
                .is_ok(),
            valid
        );
    }
}

#[test]
fn balance_changes_cannot_settle_or_replay_an_existing_transfer() {
    for outcome in [
        None,
        Some(Record::Credited),
        Some(Record::TransferAccepted { id: 77 }),
        Some(Record::TransferRejected {
            id: 77,
            reason: "insufficient balance".into(),
        }),
        Some(Record::TransferUnknown {
            id: 77,
            reason: "timeout".into(),
        }),
    ] {
        let mut rows = vec![Record::Buy {
            owner: Address::ZERO,
            account: 1,
            symbol: "BTC".into(),
            token: Address::ZERO,
            client_id: "buy".into(),
            submitted_at: 1,
        }];
        assert!(transfer_state(&rows).unwrap().is_none());
        rows.push(Record::Transfer {
            id: 77,
            before: U256::from(2),
            expected: U256::from(4),
        });
        let accepted = matches!(outcome, Some(Record::TransferAccepted { .. }));
        let rejected = matches!(outcome, Some(Record::TransferRejected { .. }));
        rows.extend(outcome);
        if rejected {
            assert!(
                transfer_state(&rows)
                    .unwrap_err()
                    .to_string()
                    .contains("insufficient balance")
            );
            continue;
        }
        let transfer = transfer_state(&rows).unwrap().unwrap();
        assert!(transfer.report(U256::from(2)).is_err());
        assert_eq!(transfer.report(U256::from(99)).is_ok(), accepted);
        rows.truncate(2);
        rows.push(Record::TransferAccepted { id: 78 });
        assert!(transfer_state(&rows).is_err());
    }
}
