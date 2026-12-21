use super::{Health, Network, valid_id};
use stilra_json::{Value, parse};

pub(super) fn info(bytes: &[u8]) -> Option<(Health, String)> {
    device(&parse(bytes).ok()?)
}

pub(super) fn valid_device_id(id: &str) -> bool {
    id.len() == 10 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn device(value: &Value) -> Option<(Health, String)> {
    let id = value.get("address").as_str()?;
    if !valid_device_id(id) {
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
    memberships(&parse(bytes).ok()?, health)
}

pub(super) fn status(bytes: &[u8]) -> Option<(Health, String, Vec<Network>)> {
    let value = parse(bytes).ok()?;
    let (health, id) = device(value.get("info"))?;
    Some((health, id, memberships(value.get("networks"), health)?))
}

fn memberships(value: &Value, health: Health) -> Option<Vec<Network>> {
    let Value::List(items) = value else {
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
    let name = if name.is_empty() || name.contains(stilra_announce::reorders) {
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
        interface: value
            .get("portDeviceName")
            .as_str()
            .filter(|s| valid_interface(s))
            .map(str::to_owned),
        neighbors: None,
        devices: None,
        members_updated_at: None,
        peers: None,
    })
}

pub(super) fn valid_interface(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 16
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_names_cannot_reorder_the_panel() {
        for (name, shown) in [
            ("Home lab", "Home lab"),
            ("خانه\u{200c}ها", "خانه\u{200c}ها"),
            ("Home\u{202e}bal", "Unnamed network"),
            ("Home\u{61c}", "Unnamed network"),
            (r"a\nb", "Unnamed network"),
        ] {
            let body = format!(r#"[{{"nwid":"0123456789abcdef","status":"OK","name":"{name}"}}]"#);
            let parsed = networks(body.as_bytes(), Health::Online).unwrap();
            assert_eq!(parsed[0].name, shown, "{name:?}");
        }
    }

    #[test]
    fn port_device_name_rejects_path_traversal() {
        for bad in [
            "",
            ".",
            "..",
            "../eth0",
            "../../etc",
            "zt1/ifindex",
            "zt 1",
            "zt1\n",
            "0123456789abcdef",
        ] {
            assert!(!valid_interface(bad), "expected reject for {bad:?}");
            let body = format!(
                r#"[{{"nwid":"0123456789abcdef","status":"OK","portDeviceName":{bad:?}}}]"#
            );
            let parsed = networks(body.as_bytes(), Health::Online).unwrap();
            assert_eq!(parsed[0].interface, None, "accepted traversal {bad:?}");
        }
        for good in ["zt1", "ztyqzc7q4a", "eth0", "br-0", "vlan.10"] {
            assert!(valid_interface(good), "expected accept for {good:?}");
        }
    }
}
