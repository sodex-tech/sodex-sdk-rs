use sodex_sdk::{Market, trading::TradingClient};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = TradingClient::testnet()?;
    let requested = std::env::args().nth(1);
    let symbols = client.perps_symbols(None).await?;
    let mut active = symbols
        .iter()
        .filter(|symbol| symbol.rules.status == "TRADING");
    let symbol = match requested {
        Some(name) => active.find(|symbol| symbol.rules.name == name),
        None => active
            .clone()
            .find(|symbol| symbol.rules.name == "BTC-USD")
            .or_else(|| active.next()),
    }
    .ok_or("no matching active testnet perpetual market")?;
    let book = client
        .order_book(Market::Perps, &symbol.rules.name, Some(5))
        .await?;
    let mut bids = book.bids.clone();
    let mut asks = book.asks.clone();
    bids.sort_by_key(|level| std::cmp::Reverse(level.0));
    asks.sort_by_key(|level| level.0);
    for (side, levels) in [("bid", bids), ("ask", asks)] {
        for (price, quantity) in levels.into_iter().take(5) {
            println!("{side} {price} × {quantity}");
        }
    }
    println!(
        "{} best bid {:?}, best ask {:?}",
        symbol.rules.name,
        book.best_bid(),
        book.best_ask()
    );
    Ok(())
}
