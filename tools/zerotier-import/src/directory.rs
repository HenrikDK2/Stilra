//! Reduces an administrator export to authorized members and their virtual fields.

use crate::json::Json;
use crate::text::{printable, quote, strip};
use std::collections::HashSet;
use std::net::IpAddr;

pub const MAX_OUTPUT: usize = 1024 * 1024;

/// Any rejected export; the caller reports one fixed message.
#[derive(Debug)]
pub struct Invalid;

type Checked<T> = Result<T, Invalid>;

/// Device identifier and the raw address values of one authorized record.
type Selected<'a> = (&'a Json, Vec<&'a Json>);

pub fn check(condition: bool) -> Checked<()> {
    if condition { Ok(()) } else { Err(Invalid) }
}

/// A hex string of exactly `size` digits, lowercased.
pub fn identifier(value: &Json, size: usize) -> Checked<String> {
    let text = value.as_str().ok_or(Invalid)?;
    check(text.len() == size && text.bytes().all(|byte| byte.is_ascii_hexdigit()))?;

    Ok(text.to_ascii_lowercase())
}

fn member<'a>(record: &'a Json, key: &str) -> Checked<&'a Json> {
    record.get(key).ok_or(Invalid)
}

/// An optional array field; absent means empty, any other type is invalid.
fn list<'a>(record: &'a Json, key: &str) -> Checked<Vec<&'a Json>> {
    match record.get(key) {
        None => Ok(Vec::new()),
        Some(value) => Ok(value.as_array().ok_or(Invalid)?.iter().collect()),
    }
}

/// A field that falls back to empty when missing or falsy.
fn list_or_empty<'a>(record: &'a Json, key: &str) -> Checked<Vec<&'a Json>> {
    match record.get(key).filter(|value| value.truthy()) {
        None => Ok(Vec::new()),
        Some(value) => Ok(value.as_array().ok_or(Invalid)?.iter().collect()),
    }
}

fn same_device(first: &Json, second: &Json) -> Checked<()> {
    check(identifier(first, 10)? == identifier(second, 10)?)
}

fn central(record: &Json) -> Checked<Option<Selected<'_>>> {
    let status = member(record, "status")?;
    check(matches!(
        status.as_str(),
        Some("authorized" | "not_authorized" | "rejected")
    ))?;

    if status.as_str() != Some("authorized") {
        return Ok(None);
    }

    let mut addresses = list(record, "ipv4Assignments")?;
    addresses.extend(list(record, "ipv6Assignments")?);

    for field in ["ipAssignment6plane", "ipAssignmentRfc4193"] {
        addresses.extend(record.get(field).filter(|value| value.truthy()));
    }

    Ok(Some((member(record, "deviceId")?, addresses)))
}

fn legacy(record: &Json) -> Checked<Option<Selected<'_>>> {
    let config = member(record, "config")?;

    if !config.truthy() {
        return Ok(None);
    }

    check(config.is_object())?;

    if config.get("authorized") != Some(&Json::Bool(true)) {
        return Ok(None);
    }

    let device = match record.get("nodeId").filter(|value| value.truthy()) {
        Some(node) => node,
        None => member(config, "id")?,
    };

    if let Some(id) = config.get("id").filter(|value| value.truthy()) {
        same_device(id, device)?;
    }

    Ok(Some((device, list_or_empty(config, "ipAssignments")?)))
}

fn controller(record: &Json) -> Checked<Option<Selected<'_>>> {
    if record.get("authorized") != Some(&Json::Bool(true)) {
        return Ok(None);
    }

    let device = match record.get("id").filter(|value| value.truthy()) {
        Some(id) => id,
        None => member(record, "address")?,
    };

    if let Some(address) = record.get("address").filter(|value| value.truthy()) {
        same_device(address, device)?;
    }

    Ok(Some((device, list_or_empty(record, "ipAssignments")?)))
}

fn manual(record: &Json) -> Checked<Option<Selected<'_>>> {
    if record.get("authorized") != Some(&Json::Bool(true)) {
        return Ok(None);
    }

    Ok(Some((
        member(record, "deviceId")?,
        list(record, "addresses")?,
    )))
}

fn fields<'a>(record: &'a Json, provider: &str) -> Checked<Option<Selected<'a>>> {
    match provider {
        "central" => central(record),
        "legacy" => legacy(record),
        "controller" => controller(record),
        "manual" => manual(record),
        _ => Err(Invalid),
    }
}

/// Canonical, deduplicated addresses; zone identifiers and non-addresses are invalid.
fn addresses(values: &[&Json]) -> Checked<Vec<String>> {
    let mut ips = Vec::new();
    let mut seen = HashSet::new();

    for value in values {
        let text = value.as_str().ok_or(Invalid)?;
        check(!text.contains('%'))?;
        let ip = text.parse::<IpAddr>().map_err(|_| Invalid)?;

        if seen.insert(ip) {
            ips.push(ip.to_string());
        }
    }

    Ok(ips)
}

/// One published member as compact JSON, or `None` for hidden and unauthorized records.
fn entry(
    record: &Json,
    network: &str,
    provider: &str,
    seen: &mut HashSet<String>,
) -> Checked<Option<String>> {
    check(record.is_object())?;
    let key = if provider == "controller" {
        "nwid"
    } else {
        "networkId"
    };

    if provider != "manual" || record.get(key).is_some() {
        check(identifier(member(record, key)?, 16)? == network)?;
    }

    if record.get("hidden").is_some_and(Json::truthy) {
        return Ok(None);
    }

    let Some((device, values)) = fields(record, provider)? else {
        return Ok(None);
    };

    let device = identifier(device, 10)?;
    check(seen.insert(device.clone()))?;
    let ips = addresses(&values)?;
    let mut out = format!(r#"{{"deviceId":"{device}","authorized":true,"addresses":["#);

    for (index, ip) in ips.iter().enumerate() {
        out.push_str(if index == 0 { "\"" } else { ",\"" });
        out.push_str(ip);
        out.push('"');
    }

    out.push(']');

    if let Some(name) = record
        .get("name")
        .and_then(Json::as_str)
        .filter(|name| printable(name))
    {
        let name = strip(name);

        if !name.is_empty() {
            out.push_str(",\"name\":");
            quote(name, &mut out);
        }
    }

    out.push('}');

    Ok(Some(out))
}

/// The published snapshot for one network. `modified` is the export file's age in epoch seconds,
/// used unless the manual format carries its own `updatedAt`; `now` bounds both.
pub fn snapshot(
    data: &Json,
    network: &str,
    provider: &str,
    modified: i64,
    now: i64,
) -> Checked<Vec<u8>> {
    let (updated, rows) = if provider == "manual" {
        check(data.is_object())?;
        check(identifier(member(data, "networkId")?, 16)? == network)?;
        let Json::Int(updated) = member(data, "updatedAt")? else {
            return Err(Invalid);
        };

        (*updated, member(data, "members")?)
    } else {
        (modified, data)
    };

    check(0 < updated && updated <= now)?;
    let mut seen = HashSet::new();
    let mut members = Vec::new();

    for record in rows.as_array().ok_or(Invalid)? {
        members.extend(entry(record, network, provider, &mut seen)?);
    }

    let payload = format!(
        r#"{{"networkId":"{network}","updatedAt":{updated},"members":[{}]}}"#,
        members.join(",")
    );
    check(payload.len() <= MAX_OUTPUT)?;

    Ok(payload.into_bytes())
}
