//! DRM fdinfo memory categories retain their distinct meanings and raw evidence.

use crate::json::Value;
use crate::obj;
use std::collections::BTreeSet;

pub const CATEGORIES: [&str; 5] = ["total", "shared", "resident", "active", "purgeable"];
const PREFIXES: [(&str, &str); 6] = [
    ("drm-total-", "total"),
    ("drm-shared-", "shared"),
    ("drm-resident-", "resident"),
    ("drm-memory-", "resident"),
    ("drm-active-", "active"),
    ("drm-purgeable-", "purgeable"),
];

pub struct Counter {
    pub key: String,
    pub category: &'static str,
    pub region: String,
    pub raw: Value,
    pub bytes: Option<u64>,
    pub reason: Option<&'static str>,
}

pub fn memory_key(key: &str) -> Option<(&'static str, &str)> {
    if key.starts_with("drm-total-cycles-") {
        return None;
    }

    for (prefix, category) in PREFIXES {
        if let Some(region) = key.strip_prefix(prefix)
            && !region.is_empty()
            && !region.chars().any(|character| {
                character.is_whitespace() || character.is_control() || character == ':'
            })
        {
            return Some((category, region));
        }
    }

    None
}

pub fn memory_family(key: &str) -> bool {
    !key.starts_with("drm-total-cycles-")
        && PREFIXES.iter().any(|(prefix, _)| key.starts_with(prefix))
}

pub fn unsigned(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn bytes(text: &str) -> Result<u64, &'static str> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let Some(value) = words.first().and_then(|word| unsigned(word)) else {
        return Err("invalid_or_overflowing_integer");
    };
    let multiplier = match words.as_slice() {
        [_] | [_, "B"] => 1,
        [_, "KiB"] => 1024,
        [_, "MiB"] => 1024 * 1024,
        _ => return Err("unsupported_or_malformed_unit"),
    };

    value
        .checked_mul(multiplier)
        .ok_or("byte_conversion_overflow")
}

pub fn text_counter(key: &str, raw: &str) -> Option<Counter> {
    let (category, region) = memory_key(key)?;
    let parsed = bytes(raw);
    Some(Counter {
        key: key.to_string(),
        category,
        region: region.to_string(),
        raw: raw.into(),
        bytes: parsed.ok(),
        reason: parsed.err(),
    })
}

pub fn byte_counter(key: &str, raw: &Value) -> Option<Counter> {
    let (category, region) = memory_key(key)?;
    let bytes = match raw {
        Value::Int(_) | Value::Big(_) => raw.as_i128().and_then(|value| u64::try_from(value).ok()),
        _ => None,
    };
    Some(Counter {
        key: key.to_string(),
        category,
        region: region.to_string(),
        raw: raw.clone(),
        bytes,
        reason: bytes
            .is_none()
            .then_some("invalid_or_unavailable_byte_counter"),
    })
}

fn row(region: &str, category: &str, counters: &[Counter]) -> Value {
    let matching: Vec<&Counter> = counters
        .iter()
        .filter(|counter| counter.region == region && counter.category == category)
        .collect();
    let first = matching.first().and_then(|counter| counter.bytes);
    let reason = if matching.is_empty() {
        Some("counter_not_reported")
    } else if let Some(reason) = matching.iter().find_map(|counter| counter.reason) {
        Some(reason)
    } else if matching.iter().any(|counter| counter.bytes != first) {
        Some("conflicting_counters_or_aliases")
    } else {
        None
    };

    let raw: Vec<Value> = matching
        .iter()
        .map(|counter| obj! { "key" => &counter.key, "value" => &counter.raw })
        .collect();
    obj! {
        "region" => region,
        "category" => category,
        "bytes" => if reason.is_none() { first } else { None },
        "status" => if reason.is_none() { "complete" } else { "unavailable" },
        "reason" => reason,
        "raw" => raw,
    }
}

pub fn memory_rows(counters: &[Counter]) -> Vec<Value> {
    let regions: BTreeSet<&str> = counters
        .iter()
        .map(|counter| counter.region.as_str())
        .collect();
    regions
        .into_iter()
        .flat_map(|region| {
            CATEGORIES
                .iter()
                .map(move |category| row(region, category, counters))
        })
        .collect()
}

pub fn pci_device(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 12 || bytes[4] != b':' || bytes[7] != b':' || bytes[10] != b'.' {
        return false;
    }

    let parts: Vec<&str> = text.split([':', '.']).collect();
    parts.len() == 4
        && parts.iter().zip([4, 2, 2, 1]).all(|(part, width)| {
            part.len() == width && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        && u8::from_str_radix(parts[2], 16).is_ok_and(|device| device <= 31)
        && u8::from_str_radix(parts[3], 16).is_ok_and(|function| function <= 7)
}

#[cfg(test)]
mod tests;
