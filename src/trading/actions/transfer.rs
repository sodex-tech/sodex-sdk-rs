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

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferRoute {
    SpotToPerps,
    SpotToEvm,
    PerpsToSpot,
}

impl TransferRoute {
    pub fn market(self) -> Market {
        match self {
            Self::SpotToPerps | Self::SpotToEvm => Market::Spot,
            Self::PerpsToSpot => Market::Perps,
        }
    }

    fn destination(self) -> &'static str {
        match self {
            Self::SpotToPerps => "perps",
            Self::SpotToEvm => "owner_evm_wallet",
            Self::PerpsToSpot => "spot",
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::SpotToEvm => 2,
            Self::SpotToPerps => 3,
            Self::PerpsToSpot => 5,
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
    pub amount: Decimal,
    pub route: TransferRoute,
}

impl Transfer {
    pub fn prepare(&self, network: Network) -> Result<PreparedAction> {
        validate_account(self.id)?;
        validate_account(self.from_account_id)?;
        const DESTINATION: u64 = 999;
        if self.from_account_id == DESTINATION {
            return Err(invalid(
                "transfer source must differ from destination account 999",
            ));
        }
        if self.route.market() == Market::Spot
            && (self.from_account_id > i64::MAX as u64 || self.id > i64::MAX as u64)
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
            to_account_id: DESTINATION,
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
                "id":self.id, "account_id":self.from_account_id,"source":self.route.market(),
                "destination":self.route.destination(),"coin_id":self.coin.id,"asset":self.coin.name,"amount":amount,
            }),
            self.id.to_string(),
        )
    }
}
