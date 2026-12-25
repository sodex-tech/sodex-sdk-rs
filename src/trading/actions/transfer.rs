//! Account transfers through the signed Trading API.
use super::{
    kind::ActionKind,
    orders::validation::{invalid, validate_account},
    prepared::PreparedAction,
    validate_wire_decimal,
};

use crate::{Decimal, Market, Network, Result};

use serde::{Deserialize, Serialize};
use serde_json::json;

const TREASURY: u64 = 999;

/// Source market and settlement destination for an asset transfer.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferRoute {
    SpotToPerps,
    /// Withdraw from Spot to the account owner’s EVM wallet.
    SpotToEvm,
    PerpsToSpot,
    /// Transfer to another account in the same market.
    Internal {
        market: Market,
        to_account_id: u64,
    },
    /// Transfer within a market between a main account and a subaccount.
    Subaccount {
        market: Market,
        to_account_id: u64,
    },
}

impl TransferRoute {
    /// Market from which the asset is debited.
    pub fn market(self) -> Market {
        match self {
            Self::SpotToPerps | Self::SpotToEvm => Market::Spot,
            Self::PerpsToSpot => Market::Perps,
            Self::Internal { market, .. } | Self::Subaccount { market, .. } => market,
        }
    }

    /// Destination account encoded in the request. Cross-market and EVM routes use the treasury.
    pub fn destination_account_id(&self) -> u64 {
        match *self {
            Self::SpotToPerps | Self::SpotToEvm | Self::PerpsToSpot => TREASURY,
            Self::Internal { to_account_id, .. } | Self::Subaccount { to_account_id, .. } => {
                to_account_id
            }
        }
    }

    fn destination(self) -> &'static str {
        match self {
            Self::SpotToPerps => "perps",
            Self::SpotToEvm => "owner_evm_wallet",
            Self::PerpsToSpot => "spot",
            Self::Internal { .. } => "internal",
            Self::Subaccount { .. } => "subaccount",
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::SpotToEvm => 2,
            Self::SpotToPerps => 3,
            Self::PerpsToSpot => 5,
            Self::Internal { .. } => 4,
            Self::Subaccount { .. } => 7,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TransferCoin {
    pub id: u64,
    pub name: String,
    pub precision: u32,
}

#[derive(Debug, Clone)]
pub struct Transfer {
    pub id: u64,
    pub from_account_id: u64,
    pub coin: TransferCoin,
    /// Positive amount in units of the transferred asset.
    pub amount: Decimal,
    pub route: TransferRoute,
}

impl Transfer {
    pub fn prepare(&self, network: Network) -> Result<PreparedAction> {
        validate_account(self.id)?;
        validate_account(self.from_account_id)?;
        let destination = self.route.destination_account_id();
        if self.from_account_id == TREASURY
            || destination == 0
            || self.from_account_id == destination
        {
            return Err(invalid(
                "transfer requires distinct positive accounts and a non-treasury source",
            ));
        }
        if self.route.market() == Market::Spot
            && [self.from_account_id, destination, self.id]
                .into_iter()
                .any(|id| id > i64::MAX as u64)
        {
            return Err(invalid(
                "Spot transfer account and request IDs must fit int64",
            ));
        }
        if self.coin.precision > 18 {
            return Err(invalid("transfer coin precision exceeds 18"));
        }
        validate_wire_decimal(self.amount, "amount")?;
        let amount = self.amount.normalize();
        if amount <= Decimal::ZERO || amount.scale() > self.coin.precision {
            return Err(invalid(
                "transfer amount must be positive and within the coin precision",
            ));
        }
        #[derive(Serialize)]
        struct Body {
            id: u64,
            #[serde(rename = "fromAccountID")]
            from_account_id: u64,
            #[serde(rename = "toAccountID")]
            to_account_id: u64,
            #[serde(rename = "coinID")]
            coin_id: u64,
            amount: Decimal,
            #[serde(rename = "type")]
            kind: u8,
        }
        let body = Body {
            id: self.id,
            from_account_id: self.from_account_id,
            to_account_id: destination,
            coin_id: self.coin.id,
            amount,
            kind: self.route.code(),
        };
        PreparedAction::new(
            network,
            self.route.market(),
            ActionKind::TransferAsset,
            body,
            json!({
                "id": self.id,
                "account_id": self.from_account_id,
                "source": self.route.market(),
                "destination": self.route.destination(),
                "to_account_id": destination,
                "coin_id": self.coin.id,
                "asset": self.coin.name,
                "amount": amount,
            }),
            self.id.to_string(),
        )
    }
}
