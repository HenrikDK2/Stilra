use super::{Health, Network, valid_id};
use stilra_json::{Value, parse};

pub(super) fn info(bytes: &[u8]) -> Option<(Health, String)> {
    let value = parse(bytes).ok()?;
    let id = value.get("address").as_str()?;
    if id.len() != 10 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let health = if value.get("online").as_bool()? {
        Health::Online
    } else {
        Health::Offline
    };
    Some((health, id.to_owned()))
}

pub(super) fn networks(bytes: &[u8], health: Health) -> Option<Vec<Network>> {
    let Value::List(items) = parse(bytes).ok()? else {
        return None;
    };
    items.iter().map(|value| network(value, health)).collect()
}

fn network(value: &Value, health: Health) -> Option<Network> {
    let id = value
        .get("nwid")
        .as_str()
        .or_else(|| value.get("id").as_str())?;
    if !valid_id(id) {
        return None;
    }
    let name = value.get("name").s().trim();
    let name = if name.is_empty() || name.contains(char::is_control) {
        "Unnamed network"
    } else {
        name
    };
    let raw = value.get("status").s();
    let status = match raw {
        "OK" => "Authorized",
        "ACCESS_DENIED" => "Access denied",
        "REQUESTING_CONFIGURATION" => "Pending",
        "NOT_FOUND" => "Not found",
        "PORT_ERROR" => "Port error",
        "CLIENT_TOO_OLD" => "Update required",
        "AUTHENTICATION_REQUIRED" => "Sign-in required",
        _ => "Unknown",
    };
    let addresses = value
        .get("assignedAddresses")
        .items()
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|s| s.split('/').next()?.parse::<std::net::IpAddr>().ok())
        .map(|ip| ip.to_string())
        .collect();

    Some(Network {
        id: id.into(),
        name: name.into(),
        status: status.into(),
        connected: health == Health::Online && raw == "OK",
        addresses,
        devices: None,
    })
}
