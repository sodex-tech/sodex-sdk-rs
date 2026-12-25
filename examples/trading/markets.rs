use sodex_sdk::trading::TradingClient;

#[tokio::main(flavor = "current_thread")]
async fn main() -> sodex_sdk::Result<()> {
    let client = TradingClient::testnet()?;
    if std::env::args().nth(1).as_deref() == Some("coins") {
        for coin in client.spot_coins(None).await? {
            println!(
                "Spot coin_id={} {} precision={}",
                coin.id, coin.name, coin.precision
            );
        }
        for coin in client.perps_coins(None).await? {
            println!(
                "Perps coin_id={} {} precision={} margin_ratio={}",
                coin.id, coin.name, coin.precision, coin.margin_ratio
            );
        }
        if let Some(pair) = client.spot_symbols(None).await?.first() {
            println!(
                "{}: use symbol_id={} for orders, base coin_id={} for transfers",
                pair.rules.name, pair.rules.id, pair.base_coin_id
            );
        }
        return Ok(());
    }
    for market in client.spot_symbols(None).await? {
        let r = market.rules;
        println!(
            "Spot {} {} tick={} step={} minimum notional={}",
            r.name, r.status, r.tick_size, r.step_size, r.min_notional
        );
    }
    for market in client.perps_symbols(None).await? {
        let r = market.rules;
        println!(
            "Perps {} {} tick={} step={} minimum notional={} max leverage={} tiers={:?}",
            r.name,
            r.status,
            r.tick_size,
            r.step_size,
            r.min_notional,
            market.max_leverage,
            market.margin_tiers
        );
    }
    Ok(())
}
