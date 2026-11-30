use sodex_sdk::{
    Decimal, Network,
    trading::transfer::{Transfer, TransferCoin, TransferRoute},
};

#[test]
fn transfer_routes_preserve_reference_and_precision() {
    for (route, kind) in [
        (TransferRoute::SpotToEvm, 2),
        (TransferRoute::SpotToPerps, 3),
        (TransferRoute::PerpsToSpot, 5),
    ] {
        let mut request = Transfer {
            id: 1234,
            from_account_id: 42,
            coin: TransferCoin {
                id: 0,
                name: "vUSDC".into(),
                precision: 6,
            },
            amount: "1.000001".parse().unwrap(),
            route,
        };
        let action = request.prepare(Network::Testnet).unwrap();
        assert_eq!(action.reference(), "1234");
        assert_eq!(action.market(), route.market());
        assert_eq!(
            action.body(),
            format!(
                r#"{{"id":1234,"fromAccountID":42,"toAccountID":999,"coinID":0,"amount":"1.000001","type":{kind}}}"#
            )
        );
        request.amount = "0.0000001".parse().unwrap();
        assert!(request.prepare(Network::Testnet).is_err());
        request.amount = -Decimal::ONE;
        assert!(request.prepare(Network::Testnet).is_err());
    }
}

#[cfg(feature = "evm")]
#[test]
fn valuechain_deposit_and_signed_transaction_preview() {
    use alloy::{
        consensus::{SignableTransaction, TxEnvelope, TxLegacy},
        eips::eip2718::Encodable2718,
        signers::{SignerSync, local::PrivateKeySigner},
    };
    use sodex_sdk::{
        Address, Market, U256,
        evm::{CLOB_GATEWAY, inspect_signed_transaction, trading_deposit},
    };
    let signer = PrivateKeySigner::from_slice(&[0x38; 32]).unwrap();
    let deposit = trading_deposit(
        signer.address(),
        Address::ZERO,
        U256::from(7),
        Market::Perps,
    )
    .unwrap();
    assert_eq!(deposit.to, CLOB_GATEWAY);
    assert_eq!(deposit.value, U256::from(7));
    assert_eq!(deposit.data.len(), 4 + 4 * 32);
    let tx = TxLegacy {
        chain_id: Some(Network::Testnet.chain_id()),
        nonce: 2,
        gas_price: 1,
        gas_limit: 60000,
        to: deposit.to.into(),
        value: deposit.value,
        input: deposit.data.clone(),
    };
    let signature = signer.sign_hash_sync(&tx.signature_hash()).unwrap();
    let raw = TxEnvelope::from(tx.into_signed(signature)).encoded_2718();
    let preview = inspect_signed_transaction(Network::Testnet, &raw).unwrap();
    assert_eq!(preview.from, signer.address());
    assert_eq!(preview.data, deposit.data);
    assert!(inspect_signed_transaction(Network::Mainnet, &raw).is_err());
    assert!(inspect_signed_transaction(Network::Testnet, &[raw, vec![0]].concat()).is_err());
}

#[cfg(feature = "http")]
#[test]
fn mirror_withdrawal_encoding_has_exact_dynamic_fields() {
    use alloy::sol_types::{SolType, sol_data};
    use sodex_sdk::{
        NetworkConfig, U256,
        mirror::{MirrorClient, WithdrawalCommand},
    };
    let command = WithdrawalCommand {
        asset: "USDC".into(),
        chain: "BASE_ETH".into(),
        receiver: "receiver:tag".into(),
        raw_amount: U256::from(1_000_000),
        route_type: 1,
        route_memo: "".into(),
        return_to_clob: true,
    };
    let encoded = command.encode().unwrap();
    type Command = (
        sol_data::String,
        sol_data::String,
        sol_data::String,
        sol_data::Uint<256>,
        sol_data::Uint<8>,
        sol_data::String,
        sol_data::Bool,
    );
    let fields = Command::abi_decode_params(&encoded).unwrap();
    assert_eq!(fields.2, "receiver:tag");
    assert_eq!(fields.3, U256::from(1_000_000));
    assert_eq!(fields.4, 1);
    assert!(MirrorClient::new(NetworkConfig::new(Network::Testnet)).is_err());
}
