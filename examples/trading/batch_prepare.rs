use sodex_sdk::{
    Market, Network,
    trading::{
        advanced::prepare_batch,
        signing::{OrderKind, OrderRequest, Side, TimeInForce},
        types::Symbol,
    },
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let symbol: Symbol = serde_json::from_str(include_str!("../../tests/fixtures/symbol.json"))?;
    let prepare = |client_id: &str, price: u32| OrderRequest {
        account_id: 42,
        client_order_id: client_id.into(),
        side: Side::Buy,
        order: OrderKind::Limit {
            price: price.into(),
            quantity: "0.001".parse().expect("valid decimal"),
            time_in_force: TimeInForce::PostOnly,
        },
        reduce_only: false,
    };
    let first = prepare("batch-one", 50_000);
    let second = prepare("batch-two", 49_000);
    let batch = prepare_batch(&[
        first.prepare(Network::Testnet, Market::Perps, &symbol)?,
        second.prepare(Network::Testnet, Market::Perps, &symbol)?,
    ])?;
    for market in [Market::Spot, Market::Perps] {
        let attributed = |request: &OrderRequest, id| {
            request.prepare_with_builder(
                Network::Testnet,
                market,
                &symbol,
                sodex_sdk::trading::signing::OrderBuilder { id, fee: 10 },
            )
        };
        let same = prepare_batch(&[attributed(&first, 7)?, attributed(&second, 7)?])?;
        println!("{} common builder: {}", market.name(), same.body());
        let mixed = prepare_batch(&[attributed(&first, 7)?, attributed(&second, 8)?]);
        println!(
            "{} mixed attribution: {}",
            market.name(),
            mixed.expect_err("different builders")
        );
    }
    println!(
        "{}\nreferences={}\nbody={}",
        batch.preview(),
        batch.reference(),
        batch.body()
    );
    Ok(())
}
