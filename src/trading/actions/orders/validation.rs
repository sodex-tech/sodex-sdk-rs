use crate::trading::actions::validate_wire_decimal;
use crate::trading::models::rest::market::OrderRules;
use crate::{Decimal, Error, ErrorKind, Result};

pub(in crate::trading) fn validate_identifier(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 36
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(invalid(
            "identifier must contain 1 to 36 ASCII letters, digits, underscores or hyphens",
        ));
    }
    Ok(())
}

pub(in crate::trading) fn validate_account(id: u64) -> Result<()> {
    if id == 0 {
        return Err(invalid("account ID must be positive"));
    }
    Ok(())
}

pub(in crate::trading::actions) fn validate_symbol_id(id: u64) -> Result<()> {
    if id == 0 {
        return Err(invalid("symbol ID must be positive"));
    }
    Ok(())
}

pub(in crate::trading::actions) fn validate_active(symbol: &OrderRules<'_>) -> Result<()> {
    if symbol.status != "TRADING" {
        return Err(invalid("symbol is not open for trading"));
    }
    Ok(())
}

pub(in crate::trading::actions) fn positive_decimal(value: Decimal, field: &str) -> Result<()> {
    validate_wire_decimal(value, field)?;
    if value <= Decimal::ZERO {
        return Err(invalid(format!("{field} must be positive")));
    }
    Ok(())
}

pub(in crate::trading) fn validate_price(
    price: Decimal,
    symbol: &OrderRules<'_>,
    label: &str,
) -> Result<()> {
    aligned(price, symbol.tick_size, symbol.price_precision, label)?;
    bounds(price, symbol.min_price, symbol.max_price, label)
}

pub(in crate::trading) fn validate_quantity(
    quantity: Decimal,
    symbol: &OrderRules<'_>,
    market_order: bool,
) -> Result<()> {
    aligned(
        quantity,
        symbol.step_size,
        symbol.quantity_precision,
        "quantity",
    )?;
    bounds(
        quantity,
        symbol.min_quantity,
        symbol.max_quantity,
        "quantity",
    )?;
    if market_order {
        bounds(
            quantity,
            symbol.market_min_quantity,
            symbol.market_max_quantity,
            "market quantity",
        )?;
    }
    Ok(())
}

fn aligned(value: Decimal, increment: Decimal, precision: Option<i32>, label: &str) -> Result<()> {
    validate_wire_decimal(value, label)?;
    if value <= Decimal::ZERO || value.checked_rem(increment) != Some(Decimal::ZERO) {
        return Err(invalid(format!(
            "{label} must be positive and aligned to increment {increment}"
        )));
    }
    if let Some(precision) = precision {
        let normalized = value.normalize();
        let valid = if precision >= 0 {
            normalized.scale() <= precision as u32
        } else {
            normalized.scale() == 0
                && 10i128
                    .checked_pow(precision.unsigned_abs())
                    .is_some_and(|unit| normalized.mantissa() % unit == 0)
        };
        if !valid {
            return Err(invalid(format!(
                "{label} exceeds market precision {precision}"
            )));
        }
    }
    Ok(())
}

pub(in crate::trading) fn limit_notional(
    price: Decimal,
    quantity: Decimal,
    symbol: &OrderRules<'_>,
    reduce_only: bool,
) -> Result<Decimal> {
    let notional = price
        .checked_mul(quantity)
        .ok_or_else(|| invalid("order notional overflows decimal range"))?;
    if !reduce_only {
        bounds(
            notional,
            symbol.min_notional,
            symbol.max_notional,
            "notional",
        )?;
    }
    Ok(notional)
}

pub(in crate::trading) fn validate_funds(
    funds: Decimal,
    symbol: &OrderRules<'_>,
    check_notional: bool,
) -> Result<()> {
    validate_wire_decimal(funds, "funds")?;
    if funds <= Decimal::ZERO {
        return Err(invalid("funds must be positive"));
    }
    if symbol
        .quote_coin_precision
        .is_some_and(|p| funds.normalize().scale() > u32::from(p))
    {
        return Err(invalid("funds exceed the quote coin precision"));
    }
    if check_notional {
        bounds(funds, symbol.min_notional, symbol.max_notional, "funds")?;
    }
    Ok(())
}

pub(super) fn bounds(value: Decimal, min: Decimal, max: Decimal, label: &str) -> Result<()> {
    if value < min || (max > Decimal::ZERO && value > max) {
        return Err(invalid(format!("{label} is outside the market limits")));
    }
    Ok(())
}

pub(in crate::trading) fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidInput, message)
}
