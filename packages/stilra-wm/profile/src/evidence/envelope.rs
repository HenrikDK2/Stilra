//! Parsed sidecar validation shared by readers with different identity equality policies.

use super::{CLOCK_DOMAIN, SCHEMA_VERSION};
use crate::json::Value;

pub(crate) fn validate_envelope(
    document: &Value,
    capture_id: &Value,
    boot_id: &Value,
    equal: impl Fn(&Value, &Value) -> bool,
) -> Result<(), &'static str> {
    if document.as_dict().is_none() {
        return Err("expected an evidence object");
    }

    if !matches!(document["schema_version"], Value::Int(SCHEMA_VERSION)) {
        return Err("unsupported schema_version");
    }

    let clock = Value::from(CLOCK_DOMAIN);

    for (field, expected, reason) in [
        ("clock_domain", &clock, "incompatible clock_domain"),
        ("capture_id", capture_id, "incompatible capture_id"),
        ("boot_id", boot_id, "incompatible boot_id"),
    ] {
        if !expected.truthy() || !equal(&document[field], expected) {
            return Err(reason);
        }
    }

    if document["source"].as_str().is_none()
        || document["coverage"].as_dict().is_none()
        || !matches!(document["records"], Value::List(_))
    {
        return Err("invalid evidence envelope");
    }

    Ok(())
}

#[cfg(test)]
mod tests;
