use sodex_sdk::{
    Market, Network, NetworkConfig,
    trading::{
        ws::{EventStream, Subscription, TypedEvent},
        ws_types::StreamData,
    },
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let symbol = std::env::args()
        .nth(1)
        .ok_or("pass a testnet perpetual symbol")?;
    let config = NetworkConfig::new(Network::Testnet);
    let mut stream =
        EventStream::subscribe(&config, Market::Perps, Subscription::l2_book(&symbol)?)?;
    let result = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while let Some(event) = stream.next_typed().await? {
            match event {
                TypedEvent::Data {
                    data: StreamData::DepthSnapshot(snapshot),
                    ..
                } => {
                    let book = snapshot.depth_snapshot;
                    println!(
                        "{} update={} bids={:?} asks={:?}",
                        book.symbol, book.update_id, book.bids, book.asks
                    );
                    return Ok(());
                }
                TypedEvent::Error { error } => return Err(error),
                _ => {}
            }
        }
        Err(sodex_sdk::Error::new(
            sodex_sdk::ErrorKind::ConnectionFailed,
            "stream ended",
        ))
    })
    .await;
    stream.close().await;
    result??;
    Ok(())
}
