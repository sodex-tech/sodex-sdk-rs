use super::Result;
use sodex_sdk::{
    B256,
    evm::{AlloyProvider, EvmClient},
};
use std::time::Duration;

pub async fn receipt(evm: &EvmClient, hash: B256) -> Result<alloy::rpc::types::TransactionReceipt> {
    println!("tx_hash={hash}");
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            if let Some(receipt) = evm.provider().get_transaction_receipt(hash).await? {
                let fee = u128::from(receipt.gas_used) * receipt.effective_gas_price;
                println!(
                    "success={} gas_used={} effective_gas_price={} fee_wei={fee}",
                    receipt.status(),
                    receipt.gas_used,
                    receipt.effective_gas_price
                );
                return if receipt.status() {
                    Ok(receipt)
                } else {
                    Err(format!("transaction reverted: {hash}").into())
                };
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
    .await
    .map_err(|_| format!("receipt not observed in time; query {hash} again"))?
}

pub async fn verify_withdrawal(evm: &EvmClient, coin_id: u64, token: sodex_sdk::Address) -> Result {
    let expected = evm.withdrawal_token(coin_id).await?;
    if token != expected {
        return Err(format!("Trading coin {coin_id} credits {expected}, supplied {token}").into());
    }
    Ok(())
}
