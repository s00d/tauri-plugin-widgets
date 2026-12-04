//! Lenient field readers of the typed store gate (ADR 0001): a bad value takes the field's
//! documented default instead of rejecting the whole config, a whole float (`500.0`) is an
//! integer, and values the resolver would print are kept as their text. Elements never
//! fail here: anything that is not a valid known element is [`super::WidgetElement::Unknown`].

use super::WidgetEntry;
use serde::{de::DeserializeOwned, Deserialize, Deserializer};
use serde_json::Value;
use std::collections::BTreeMap;

/// The value as `T`, or `T::default()` when it is not one.
pub fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    d: D,
) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

/// A whole number ([`crate::resolve::whole_u64`]), else `None`.
pub fn whole_u64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(crate::resolve::whole_u64(&Value::deserialize(d)?))
}

/// A whole number that fits `u32`, else `None`.
pub fn whole_u32<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Ok(whole_u64(d)?.and_then(|n| u32::try_from(n).ok()))
}

/// A required whole number (`entries[].at`): anything else rejects its object.
pub fn whole_u64_required<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    whole_u64(d)?
        .ok_or_else(|| serde::de::Error::custom("expected a whole number from 0 to 2^53 - 1"))
}

/// Config `version`: a whole number, else `1`.
pub fn version<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(whole_u32(d)?.unwrap_or(1))
}

/// `entries`: the ones with a valid `at` (resolution ignores the others); not an array: none.
pub fn entries<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<WidgetEntry>, D::Error> {
    let Value::Array(list) = Value::deserialize(d)? else {
        return Ok(Vec::new());
    };
    Ok(list
        .into_iter()
        .filter_map(|e| serde_json::from_value(e).ok())
        .collect())
}

/// `strings`: tables that are objects; a non-string value is kept as the text `{{t.key}}`
/// prints for it.
pub fn strings<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, BTreeMap<String, String>>, D::Error> {
    let Value::Object(tables) = Value::deserialize(d)? else {
        return Ok(BTreeMap::new());
    };
    Ok(tables
        .into_iter()
        .filter_map(|(locale, table)| match table {
            Value::Object(m) => Some((
                locale,
                m.iter()
                    .map(|(k, v)| (k.clone(), crate::resolve::value_text(v)))
                    .collect(),
            )),
            _ => None,
        })
        .collect())
}

/// String values of an object (source `headers`); others are dropped, as the resolver does.
pub fn string_map<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    let Value::Object(m) = Value::deserialize(d)? else {
        return Ok(BTreeMap::new());
    };
    Ok(m.into_iter()
        .filter_map(|(k, v)| Some((k, v.as_str()?.to_string())))
        .collect())
}

/// Any JSON value, `null` included (`"when": null` is a false condition, not "no
/// condition"); absent stays `None` through `#[serde(default)]`.
pub fn keep_null<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}
