use crate::{
    Decimal, Market, Result,
    trading::{
        actions::orders::validation::{invalid, validate_funds, validate_price, validate_quantity},
        advanced::{AdvancedAction, Dca, DcaSchedule, Twap},
        instrument::Instrument,
        signing::{PreparedAction, Side},
    },
};

#[derive(Debug, Clone)]
pub struct TwapParams {
    pub side: Side,
    pub quantity: Decimal,
    pub minutes: u64,
    pub randomize: bool,
    pub reduce_only: bool,
}

#[derive(Debug, Clone)]
pub struct DcaParams {
    pub side: Side,
    pub amount: Decimal,
    pub schedule: DcaSchedule,
    pub min_price: Option<Decimal>,
    pub max_price: Option<Decimal>,
    pub randomize: bool,
    pub immediate: bool,
}

impl TwapParams {
    pub fn prepare(&self, account_id: u64, instrument: &Instrument) -> Result<PreparedAction> {
        if instrument.market() == Market::Spot && self.reduce_only {
            return Err(invalid("reduce-only requires Perps"));
        }
        validate_quantity(self.quantity, &instrument.symbol().into(), false)?;
        let symbol_id = instrument.symbol().id;
        AdvancedAction::StartTwap(Twap {
            account_id,
            symbol_id,
            side: self.side as u8,
            quantity: self.quantity,
            minutes: self.minutes,
            randomize: self.randomize,
            reduce_only: (instrument.market() == Market::Perps).then_some(self.reduce_only),
        })
        .prepare(instrument.network(), instrument.market())
    }
}

impl DcaParams {
    pub fn prepare(&self, account_id: u64, instrument: &Instrument) -> Result<PreparedAction> {
        let rules = instrument.symbol().into();
        let spot = instrument.market() == Market::Spot;
        if spot && instrument.symbol().quote_coin_id != Some(0) {
            return Err(invalid(
                "Spot DCA requires a USDC quoted symbol (quoteCoinID 0)",
            ));
        }
        // The engine applies leverage-aware notional limits to Perps DCA.
        validate_funds(self.amount, &rules, spot)?;
        for price in [self.min_price, self.max_price].into_iter().flatten() {
            validate_price(price, &rules, "DCA price")?;
        }
        let symbol_id = instrument.symbol().id;
        AdvancedAction::StartDca(Dca {
            account_id,
            symbol_id,
            side: self.side as u8,
            amount: self.amount,
            schedule: self.schedule.clone(),
            min_price: self.min_price,
            max_price: self.max_price,
            randomize: self.randomize,
            immediate: self.immediate,
        })
        .prepare(instrument.network(), instrument.market())
    }
}
