//! Borrow JSON values without rounding numbers or collapsing duplicate keys.
use super::{Deadline, check};
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, SeqAccess, Visitor},
};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, fmt, marker::PhantomData};

const MAX_JSON_DEPTH: usize = 64;

/// Unique keys and their original JSON values.
pub type Members<'a> = BTreeMap<String, &'a RawValue>;
struct Fields<'a>(Option<&'a Deadline>);

impl<'de> Visitor<'de> for Fields<'_> {
    type Value = Members<'de>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut fields = Members::new();
        loop {
            check(self.0).map_err(A::Error::custom)?;
            let Some((key, value)) = map.next_entry()? else {
                return Ok(fields);
            };
            if fields.insert(key, value).is_some() {
                return Err(A::Error::custom("duplicate_key"));
            }
        }
    }
}

struct Items<'a, T>(Option<&'a Deadline>, PhantomData<T>);
impl<'de, T: Deserialize<'de>> Visitor<'de> for Items<'_, T> {
    type Value = Vec<T>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON array")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut items = Vec::new();
        loop {
            check(self.0).map_err(A::Error::custom)?;
            let Some(value) = seq.next_element()? else {
                return Ok(items);
            };
            items.push(value);
        }
    }
}

fn reason(error: serde_json::Error) -> &'static str {
    match error.to_string().split_whitespace().next() {
        Some("timeout") => "timeout",
        Some("duplicate_key") => "duplicate_keys",
        _ => "invalid_json",
    }
}

/// Parse an object without losing duplicate keys or raw value locations.
pub fn members<'a>(
    text: &'a str,
    deadline: Option<&Deadline>,
) -> Result<Members<'a>, &'static str> {
    let mut parser = serde_json::Deserializer::from_str(text);
    let result = parser.deserialize_map(Fields(deadline)).map_err(reason)?;
    parser.end().map_err(reason)?;
    Ok(result)
}

/// Stop between array elements if the scan has expired.
pub(crate) fn array<'a, T: Deserialize<'a>>(
    value: &'a RawValue,
    deadline: Option<&Deadline>,
) -> Result<Vec<T>, &'static str> {
    serde_json::Deserializer::from_str(value.get())
        .deserialize_seq(Items(deadline, PhantomData))
        .map_err(reason)
}

/// Check nested extra members before forwarding their original JSON as text.
pub fn validate(
    value: &RawValue,
    depth: usize,
    deadline: Option<&Deadline>,
) -> Result<(), &'static str> {
    check(deadline)?;
    if depth >= MAX_JSON_DEPTH {
        return Err("nesting_limit");
    }
    let child = |v| validate(v, depth + 1, deadline);
    match value.get().as_bytes().first() {
        Some(b'{') => members(value.get(), deadline)?
            .into_values()
            .try_for_each(child),
        Some(b'[') => array::<&RawValue>(value, deadline)?
            .into_iter()
            .try_for_each(child),
        _ => Ok(()),
    }
}
