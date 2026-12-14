use super::{Type, Value, code};
use crate::invalid;
use std::{collections::BTreeMap, io::Result};

/// A checked `a{sv}` view for reading a few fields without building a map.
/// Construction validates every entry; lookups scan from the end so the last duplicate wins.
pub struct DictSv<'a>(&'a [Value]);

impl<'a> DictSv<'a> {
    /// Borrow a dictionary, rejecting the entire value if any entry is malformed.
    pub fn new(value: &'a Value) -> Option<Self> {
        let items = entries(value)?;
        items
            .iter()
            .all(|item| entry(item).is_some())
            .then_some(Self(items))
    }

    /// Return the last value for `key`, with its variant wrapper removed.
    pub fn get(&self, key: &str) -> Option<&'a Value> {
        self.0
            .iter()
            .rev()
            .filter_map(entry)
            .find_map(|(name, value)| (name == key).then_some(value))
    }
}

impl Value {
    /// View an `a{sv}` dictionary as a map from key to unwrapped variant value.
    pub fn as_dict_sv(&self) -> Result<BTreeMap<&str, &Value>> {
        entries(self)
            .ok_or_else(invalid)?
            .iter()
            .map(|item| entry(item).ok_or_else(invalid))
            .collect()
    }
}

fn entries(value: &Value) -> Option<&[Value]> {
    let Value::Array(Type::Entry(key, variant), entries) = value else {
        return None;
    };

    if **key != Type::Basic(code::STRING) || **variant != Type::Basic(code::VARIANT) {
        return None;
    }

    Some(entries)
}

fn entry(item: &Value) -> Option<(&str, &Value)> {
    let Value::Entry(key, value) = item else {
        return None;
    };

    match (key.as_ref(), value.as_ref()) {
        (Value::String(key), Value::Variant(value)) => Some((key, value)),
        _ => None,
    }
}
