use crate::{
    Decimal, Market, Result,
    trading::{
        actions::orders::validation::{
            invalid, validate_active, validate_funds, validate_price, validate_quantity,
        },
        advanced::{AdvancedAction, Dca, DcaChanges, DcaSchedule, Twap, TwapTrigger},
        instrument::Instrument,
        signing::{PreparedAction, Side},
    },
};

/// Instrument-validated parameters for starting a TWAP.
#[derive(Debug, Clone)]
pub struct TwapParams {
    pub side: Side,
    /// Total quantity in units of the base asset.
    pub quantity: Decimal,
    /// Execution window in minutes.
    pub minutes: u64,
    pub randomize: bool,
    pub reduce_only: bool,
    /// Price condition checked for each scheduled slice. See [`TwapTrigger`].
    pub trigger: Option<TwapTrigger>,
    /// Optional execution limit in quote currency per unit of the base asset.
    pub limit_price: Option<Decimal>,
}

/// Instrument-validated parameters for starting a DCA schedule.
#[derive(Debug, Clone)]
pub struct DcaParams {
    pub side: Side,
    /// Quote currency amount per execution.
    pub amount: Decimal,
    pub schedule: DcaSchedule,
    pub min_price: Option<Decimal>,
    pub max_price: Option<Decimal>,
    pub randomize: bool,
    pub immediate: bool,
    /// Expiry in Unix milliseconds. Use `None` or zero for no expiry.
    pub expires_at: Option<u64>,
}

impl TwapParams {
    pub fn new(side: Side, quantity: Decimal, minutes: u64) -> Self {
        Self {
            side,
            quantity,
            minutes,
            randomize: false,
            reduce_only: false,
            trigger: None,
            limit_price: None,
        }
    }

    pub fn randomize(mut self) -> Self {
        self.randomize = true;
        self
    }

    pub fn reduce_only(mut self) -> Self {
        self.reduce_only = true;
        self
    }

    pub fn trigger(mut self, trigger: TwapTrigger) -> Self {
        self.trigger = Some(trigger);
        self
    }

    pub fn limit_price(mut self, price: Decimal) -> Self {
        self.limit_price = Some(price);
        self
    }

    pub fn prepare(&self, account_id: u64, instrument: &Instrument) -> Result<PreparedAction> {
        if instrument.market() == Market::Spot && self.reduce_only {
            return Err(invalid("reduce-only requires Perps"));
        }
        let rules = instrument.symbol().into();
        validate_active(&rules)?;
        validate_quantity(self.quantity, &rules, false)?;
        if let Some(trigger) = self.trigger {
            validate_price(trigger.price, &rules, "trigger price")?;
        }
        if let Some(price) = self.limit_price {
            validate_price(price, &rules, "limit price")?;
        }
        let symbol_id = instrument.symbol().id;
        AdvancedAction::StartTwap(Twap {
            account_id,
            symbol_id,
            side: self.side as u8,
            quantity: self.quantity,
            minutes: self.minutes,
            randomize: self.randomize,
            reduce_only: (instrument.market() == Market::Perps).then_some(self.reduce_only),
            trigger: self.trigger,
            limit_price: self.limit_price,
        })
        .prepare(instrument.network(), instrument.market())
    }
}

impl DcaParams {
    pub fn new(side: Side, amount: Decimal, schedule: DcaSchedule) -> Self {
        Self {
            side,
            amount,
            schedule,
            min_price: None,
            max_price: None,
            randomize: false,
            immediate: false,
            expires_at: None,
        }
    }

    pub fn min_price(mut self, price: Decimal) -> Self {
        self.min_price = Some(price);
        self
    }

    pub fn max_price(mut self, price: Decimal) -> Self {
        self.max_price = Some(price);
        self
    }

    pub fn randomize(mut self) -> Self {
        self.randomize = true;
        self
    }

    pub fn immediate(mut self) -> Self {
        self.immediate = true;
        self
    }

    pub fn expires_at(mut self, timestamp_ms: u64) -> Self {
        self.expires_at = Some(timestamp_ms);
        self
    }

    pub fn prepare(&self, account_id: u64, instrument: &Instrument) -> Result<PreparedAction> {
        let spot = instrument.market() == Market::Spot;
        if spot && instrument.symbol().quote_coin_id != Some(0) {
            return Err(invalid(
                "Spot DCA requires a USDC quoted symbol (quoteCoinID 0)",
            ));
        }
        // The engine applies leverage-aware notional limits when creating Perps DCA orders.
        validate_dca_instrument(
            instrument,
            Some(self.amount),
            self.min_price,
            self.max_price,
            if spot {
                NotionalCheck::Enforce
            } else {
                NotionalCheck::DeferToEngine
            },
        )?;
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
            expires_at: self.expires_at,
        })
        .prepare(instrument.network(), instrument.market())
    }
}

impl DcaChanges {
    pub(in crate::trading) fn validate_instrument(&self, instrument: &Instrument) -> Result<()> {
        // Nova checks the new amount against the symbol notional limits when modifying a DCA.
        validate_dca_instrument(
            instrument,
            self.amount,
            self.min_price,
            self.max_price,
            NotionalCheck::Enforce,
        )
    }
}

enum NotionalCheck {
    Enforce,
    DeferToEngine,
}

fn validate_dca_instrument(
    instrument: &Instrument,
    amount: Option<Decimal>,
    min_price: Option<Decimal>,
    max_price: Option<Decimal>,
    notional: NotionalCheck,
) -> Result<()> {
    let rules = instrument.symbol().into();
    validate_active(&rules)?;
    if let Some(amount) = amount {
        validate_funds(amount, &rules, matches!(notional, NotionalCheck::Enforce))?;
    }
    for price in [min_price, max_price].into_iter().flatten() {
        validate_price(price, &rules, "DCA price")?;
    }
    Ok(())
}
