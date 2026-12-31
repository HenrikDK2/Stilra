use super::{Health, Network, valid_id};
use stilra_json::{Value, parse};

pub fn info(bytes: &[u8]) -> Option<(Health, String)> {
    device(&parse(bytes).ok()?)
}

#[inline]
pub fn valid_device_id(id: &str) -> bool {
    stilra_network_api::zerotier::valid_node_id(id)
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

pub fn networks(bytes: &[u8], health: Health) -> Option<Vec<Network>> {
    memberships(&parse(bytes).ok()?, health)
}

pub fn status(bytes: &[u8]) -> Option<(Health, String, Vec<Network>)> {
    let value = parse(bytes).ok()?;
    let (health, id) = device(value.get("info"))?;
    Some((health, id, memberships(value.get("networks"), health)?))
}

fn memberships(value: &Value, health: Health) -> Option<Vec<Network>> {
    let Value::List(items) = value else {
        return None;
    };

    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(network(item, health)?);
    }
    Some(out)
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

    let assigned = value.get("assignedAddresses").items();
    let mut addresses = Vec::with_capacity(assigned.len());
    for item in assigned {
        if let Some(raw_ip) = item.as_str().and_then(|s| s.split('/').next())
            && let Ok(ip) = raw_ip.parse::<std::net::IpAddr>()
        {
            addresses.push(ip.to_string());
        }
    }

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

#[inline]
pub fn valid_interface(name: &str) -> bool {
    stilra_network_api::valid_interface(name)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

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
