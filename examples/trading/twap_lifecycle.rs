#[path = "../common/mod.rs"]
mod common;
#[path = "../common/strategy.rs"]
mod strategy;

#[tokio::main(flavor = "current_thread")]
async fn main() -> common::Result {
    strategy::Strategy::Twap.run().await
}
