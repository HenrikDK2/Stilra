//! Read additive fdinfo evidence and older maps without merging memory categories.

use crate::drm::{self, Counter};
use crate::json::Value;
use crate::obj;
use std::collections::BTreeMap;

fn integer(value: &Value) -> Option<u64> {
    match value {
        Value::Int(_) | Value::Big(_) => {
            value.as_i128().and_then(|value| u64::try_from(value).ok())
        }
        _ => None,
    }
}

fn metadata_row(process: &Value, entry: &Value) -> Option<Value> {
    let category = entry["category"].as_str()?;
    let region = entry["region"].as_str()?;

    if !drm::CATEGORIES.contains(&category) || region.is_empty() {
        return None;
    }

    let mut row = entry.clone();
    let scope = process["gpu_fdinfo"]["scope"].s();
    row.set("scope", scope);

    if scope == "process_region_aggregate" {
        row.set("device", Value::Null);
        row.set("client_id", Value::Null);
        row.set("identity_scope", "process_aggregate");
    } else if scope != "device_client" || entry["identity_scope"].s() == "unavailable" {
        row.set("device", Value::Null);
        row.set("client_id", Value::Null);
        row.set("identity_scope", "unavailable");
    }

    if !entry["bytes"].is_null() && integer(&entry["bytes"]).is_none() {
        row.set("bytes", Value::Null);
        row.set("status", "unavailable");
        row.set("reason", "invalid_byte_counter");
    }

    if row["raw"].is_null() {
        let key = format!("rolling/aggregate/drm-{category}-{region}");
        row.set(
            "raw",
            vec![obj! { "key" => &key, "value" => &process["gpu_memory_bytes"][key.as_str()] }],
        );
    }

    Some(row)
}

fn legacy_identity(device: &str, client: &str) -> (String, String) {
    if device == "rolling" && matches!(client, "aggregate" | "0") {
        return (device.to_string(), "aggregate".to_string());
    }

    if let Some(client) = drm::unsigned(client)
        && (device == "global" || drm::pci_device(device))
    {
        return (device.to_ascii_lowercase(), client.to_string());
    }

    (device.to_string(), client.to_string())
}

fn legacy_rows(process: &Value) -> Vec<Value> {
    let mut clients: BTreeMap<(String, String), Vec<Counter>> = BTreeMap::new();

    for (identity, bytes) in process["gpu_memory_bytes"].entries() {
        let parts: Vec<&str> = identity.splitn(3, '/').map(str::trim).collect();

        if let [device, client, key] = parts.as_slice()
            && let Some(mut counter) = drm::byte_counter(key, bytes)
        {
            // Keep each capture key even when its identity normalizes to another spelling.
            counter.key = identity.to_string();
            clients
                .entry(legacy_identity(device, client))
                .or_default()
                .push(counter);
        }
    }

    let mut rows = Vec::new();

    for ((device, client), counters) in clients {
        let aggregate = device == "rolling" && matches!(client.as_str(), "aggregate" | "0");
        let pdev = drm::pci_device(&device).then(|| device.to_ascii_lowercase());
        let client_id = drm::unsigned(&client).map(|value| value.to_string());
        let identity_scope = if aggregate {
            "process_aggregate"
        } else if pdev.is_some() && client_id.is_some() {
            "device_client"
        } else if device == "global" && client_id.is_some() {
            "global_client"
        } else {
            "unavailable"
        };

        for mut row in drm::memory_rows(&counters) {
            row.set("device", pdev.clone());
            row.set(
                "client_id",
                if aggregate { None } else { client_id.clone() },
            );
            row.set("device_label", device.clone());
            row.set("client_label", client.clone());
            row.set("identity_scope", identity_scope);
            row.set(
                "scope",
                if aggregate {
                    "process_region_aggregate"
                } else {
                    "legacy"
                },
            );

            if !row["bytes"].is_null() {
                row.set("status", "partial");
                row.set("reason", "legacy_fdinfo_coverage_unavailable");
            }

            rows.push(row);
        }
    }

    rows
}

pub(crate) fn regions(process: &Value) -> Vec<Value> {
    if let Value::List(rows) = &process["gpu_fdinfo"]["memory"] {
        rows.iter()
            .filter_map(|row| metadata_row(process, row))
            .collect()
    } else {
        legacy_rows(process)
    }
}

/// Observed client-accounted resident bytes, never total/shared/active/purgeable sums.
pub fn resident(process: &Value) -> Value {
    let rows = regions(process);
    let resident: Vec<&Value> = rows
        .iter()
        .filter(|row| row["category"].s() == "resident")
        .collect();

    if resident.is_empty() {
        return Value::Null;
    }

    resident
        .into_iter()
        .try_fold(0u64, |sum, row| {
            if row["identity_scope"].s() == "unavailable" {
                return None;
            }

            sum.checked_add(integer(&row["bytes"])?)
        })
        .into()
}

pub(crate) fn coverage(process: &Value) -> Value {
    let metadata = &process["gpu_fdinfo"];

    if metadata.is_null() {
        return obj! {
            "status" => "unavailable",
            "reasons" => vec!["legacy_fdinfo_coverage_unavailable"],
            "scope" => "legacy",
            "unique_physical_bytes" => false,
        };
    }

    obj! {
        "status" => &metadata["status"],
        "reasons" => &metadata["reasons"],
        "scope" => &metadata["scope"],
        "truncated" => &metadata["truncated"],
        "observed_ns" => &metadata["observed_ns"],
        "unique_physical_bytes" => false,
    }
}

/// A process aggregate alone is usable; explicitly incomplete engine reads are not.
pub(super) fn engines_available(process: &Value) -> bool {
    let metadata = &process["gpu_fdinfo"];
    if metadata.is_null() {
        let flags = &process["gpu_counter_flags"];
        // Compatibility with intermediate captures before rich fdinfo metadata.
        return flags.is_null() || integer(flags).is_some_and(|flags| flags & !(2 | 128) == 0);
    }
    if !matches!(metadata["status"].s(), "complete" | "partial") {
        return false;
    }
    let Value::List(reasons) = &metadata["reasons"] else {
        return false;
    };
    reasons.iter().all(|reason| {
        matches!(
            reason.s(),
            "process_region_aggregation"
                | "memory_region_limit"
                | "memory_counters_unavailable"
                | "invalid_memory_counter"
        )
    })
}

#[cfg(test)]
mod tests;
