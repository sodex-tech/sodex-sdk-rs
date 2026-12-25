use crate::Decimal;
use serde::{Deserialize, Deserializer};

pub(crate) fn vec_or_null<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

pub(crate) fn vec_skip_null<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(vec_or_null::<_, Option<T>>(deserializer)?
        .into_iter()
        .flatten()
        .collect())
}

pub(crate) fn decimal_or_empty_as_zero<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Decimal, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.as_str() == Some("") {
        Ok(Decimal::ZERO)
    } else {
        serde_json::from_value::<Decimal>(value).map_err(serde::de::Error::custom)
    }
}

pub(crate) fn opt_decimal_or_empty<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Decimal>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.is_null() || value.as_str() == Some("") {
        Ok(None)
    } else {
        serde_json::from_value::<Decimal>(value)
            .map(Some)
            .map_err(serde::de::Error::custom)
    }
}
