use crate::common::{Result, WriteOptions, arg, orders::AccountMarket};

use sodex_sdk::{
    Network,
    trading::{
        TradingClient,
        advanced::{AdvancedAction, DcaSchedule, ScheduleKind, StrategyCancel},
        trader::{DcaParams, TwapParams},
    },
};
use std::time::Duration;

#[allow(dead_code, reason = "each strategy has a separate example binary")]
#[derive(Clone, Copy)]
pub enum Strategy {
    Twap,
    Dca,
}

enum Start {
    Twap(TwapParams),
    Dca(DcaParams),
}

impl Strategy {
    fn name(self) -> &'static str {
        match self {
            Self::Twap => "twap",
            Self::Dca => "dca",
        }
    }

    async fn inspect(self, client: &TradingClient, t: &AccountMarket, id: u64) -> Result<bool> {
        let q = t.query();
        let (active, history, trades) = match self {
            Self::Twap => {
                let active = client
                    .active_twaps(t.market, t.owner, &q)
                    .await?
                    .twaps
                    .into_iter()
                    .find(|o| o.order_id == id);
                println!("active TWAP={active:?}");
                (
                    active.is_some(),
                    client
                        .twap_history(t.market, t.owner, &q)
                        .await
                        .map(|rows| format!("{:?}", rows.into_iter().find(|o| o.order_id == id))),
                    client.twap_trades(t.market, t.owner, &q).await,
                )
            }
            Self::Dca => {
                let active = client
                    .active_dcas(t.market, t.owner, &q)
                    .await?
                    .dcas
                    .into_iter()
                    .find(|o| o.order_id == id);
                println!("active DCA={active:?}");
                (
                    active.is_some(),
                    client
                        .dca_history(t.market, t.owner, &q)
                        .await
                        .map(|rows| format!("{:?}", rows.into_iter().find(|o| o.order_id == id))),
                    client.dca_trades(t.market, t.owner, &q).await,
                )
            }
        };
        match history {
            Ok(row) => println!("parent history={row}"),
            Err(e) => eprintln!("parent history unavailable: {e}"),
        }
        match trades {
            Ok(fills) => {
                let parent = format!("{}:{id}", self.name());
                let mut seen = std::collections::HashSet::new();
                let mut sum = sodex_sdk::Decimal::ZERO;
                for f in fills.into_iter().filter(|f| {
                    f.symbol == t.symbol && f.client_order_id == parent && seen.insert(f.trade_id)
                }) {
                    sum += f.quantity;
                    println!(
                        "parent={id} child={} trade={} qty={} price={}",
                        f.order_id, f.trade_id, f.quantity, f.price
                    );
                }
                println!("observed slice quantity (bounded history)={sum}");
            }
            Err(e) => eprintln!("slice history unavailable: {e}"),
        }
        Ok(active)
    }

    pub async fn run(self) -> Result {
        let mut args = std::env::args().skip(1);
        let mode = args.next().ok_or("choose run, inspect, or cancel")?;
        let t = AccountMarket::parse(&mut args)?;
        let client = TradingClient::testnet()?;
        let symbol = client.instrument(t.market, &t.symbol).await?;
        if mode == "inspect" {
            let id = arg(&mut args, "parent ID")?;
            self.inspect(&client, &t, id).await?;
            return Ok(());
        }
        let start = match mode.as_str() {
            "run" => {
                let side = crate::common::side(&mut args)?;
                Some(match self {
                    Self::Twap => Start::Twap(TwapParams {
                        side,
                        quantity: arg(&mut args, "total quantity")?,
                        minutes: arg(&mut args, "duration minutes")?,
                        randomize: false,
                        reduce_only: false,
                    }),
                    Self::Dca => Start::Dca(DcaParams {
                        side,
                        amount: arg(&mut args, "quote amount per execution")?,
                        schedule: DcaSchedule {
                            kind: ScheduleKind::Daily,
                            hour: arg(&mut args, "UTC hour")?,
                            day: None,
                        },
                        immediate: arg(&mut args, "immediate true/false")?,
                        randomize: false,
                        min_price: None,
                        max_price: None,
                    }),
                })
            }
            "cancel" => None,
            _ => return Err("choose run, inspect, or cancel".into()),
        };
        let existing = if start.is_none() {
            Some(arg(&mut args, "parent ID")?)
        } else {
            None
        };
        let options = WriteOptions::parse(args)?;
        let signer = options.submit.then(|| options.owner(t.owner)).transpose()?;
        let id = if let Some(start) = start {
            let action = match &start {
                Start::Twap(p) => p.prepare(t.account, &symbol),
                Start::Dca(p) => p.prepare(t.account, &symbol),
            }?;
            println!("start={}", action.preview());
            let Some(signer) = &signer else {
                return Ok(());
            };
            let trader = client.trader(t.account, signer).market(t.market);
            let id = match start {
                Start::Twap(p) => trader.start_twap(&symbol, p).await?,
                Start::Dca(p) => trader.start_dca(&symbol, p).await?,
            }
            .order_id;
            println!("parent={id}; resume using inspect or cancel");
            tokio::time::sleep(Duration::from_secs(5)).await;
            if let Err(e) = self.inspect(&client, &t, id).await {
                eprintln!("observation failed: {e}; attempting scheduled cleanup");
            }
            id
        } else {
            existing.ok_or("missing parent ID")?
        };
        let body = StrategyCancel {
            account_id: t.account,
            symbol_id: symbol.symbol().id,
            order_id: id,
        };
        let action = match self {
            Self::Twap => AdvancedAction::CancelTwap(body),
            Self::Dca => AdvancedAction::CancelDca(body),
        }
        .prepare(Network::Testnet, t.market)?;
        println!("cancel={}", action.preview());
        if let Some(signer) = &signer {
            let trader = client.trader(t.account, signer).market(t.market);
            let receipt = match self {
                Self::Twap => trader.cancel_twap(&symbol, id).await?,
                Self::Dca => trader.cancel_dca(&symbol, id).await?,
            };
            println!("{receipt:?}");
            for _ in 0..5 {
                if !self.inspect(&client, &t, id).await? {
                    println!("parent {id} absent from active list");
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            return Err(format!("parent {id} still visible; inspect again").into());
        }
        Ok(())
    }
}
