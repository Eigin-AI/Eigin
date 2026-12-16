//! Borrow JSON values without rounding numbers or collapsing duplicate keys.
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, Visitor},
};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, fmt};

const MAX_JSON_DEPTH: usize = 64;

/// Unique keys and their original JSON values.
pub type Members<'a> = BTreeMap<String, &'a RawValue>;
struct Object<'a>(Members<'a>);

impl<'de> Deserialize<'de> for Object<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Object<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut fields = Members::new();
                while let Some((key, value)) = map.next_entry()? {
                    if fields.insert(key, value).is_some() {
                        return Err(A::Error::custom("duplicate_key"));
                    }
                }
                Ok(Object(fields))
            }
        }
        d.deserialize_map(Fields)
    }
}

/// Parse an object without losing duplicate keys or raw value locations.
pub fn members(text: &str) -> Result<Members<'_>, &'static str> {
    serde_json::from_str::<Object>(text)
        .map(|object| object.0)
        .map_err(|error| {
            if error.to_string().starts_with("duplicate_key at line ") {
                "duplicate_keys"
            } else {
                "invalid_json"
            }
        })
}

/// Check nested extra members before forwarding their original JSON as text.
pub fn validate(value: &RawValue, depth: usize) -> Result<(), &'static str> {
    if depth >= MAX_JSON_DEPTH {
        return Err("nesting_limit");
    }
    match value.get().as_bytes().first() {
        Some(b'{') => members(value.get())?
            .into_values()
            .try_for_each(|v| validate(v, depth + 1)),
        Some(b'[') => serde_json::from_str::<Vec<&RawValue>>(value.get())
            .map_err(|_| "invalid_json")?
            .into_iter()
            .try_for_each(|v| validate(v, depth + 1)),
        _ => Ok(()),
    }
}
