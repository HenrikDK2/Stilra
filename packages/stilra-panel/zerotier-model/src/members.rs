//! An administrator publishes one sanitized directory per network, by atomic rename.
use std::{
    collections::HashSet,
    io::Read,
    net::IpAddr,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use super::{Device, Snapshot, valid_id};
use stilra_json::{Value, parse};

#[cfg(test)]
mod tests;

pub fn read(root: &Path, network_id: &str) -> Option<Vec<u8>> {
    const LIMIT: usize = 1 << 20;
    if !valid_id(network_id) {
        return None;
    }
    let file = stilra_sys::fs::open_regular(&root.join(format!("{network_id}.json"))).ok()?;
    let mut bytes = Vec::new();
    let size = file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).ok()?;
    (size <= LIMIT).then_some(bytes)
}

pub fn attach(snapshot: &mut Snapshot, mut fetch: impl FnMut(&str) -> Option<Vec<u8>>) {
    let Some(local) = snapshot.device_id.as_deref() else {
        return;
    };

    let mut id = String::new();
    for network in snapshot.networks.iter_mut().filter(|n| n.connected) {
        id.clone_from(&network.id);
        id.make_ascii_lowercase();
        let Some(bytes) = fetch(&id) else {
            continue;
        };
        let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            continue;
        };
        if let Some((updated, devices)) = directory(&bytes, &id, local, now.as_secs()) {
            network.members_updated_at = Some(updated);
            network.devices = Some(devices);
        }
    }
}

fn directory(bytes: &[u8], network: &str, local: &str, now: u64) -> Option<(u64, Vec<Device>)> {
    let root = parse(bytes).ok()?;
    if root.get("networkId").as_str()? != network {
        return None;
    }
    let Value::Int(updated) = *root.get("updatedAt") else {
        return None;
    };
    let updated = u64::try_from(updated).ok()?;
    if updated == 0 || updated > now {
        return None;
    }
    let Value::List(members) = root.get("members") else {
        return None;
    };

    let mut seen = HashSet::with_capacity(members.len());
    let mut devices = Vec::with_capacity(members.len());
    let mut included = false;
    for member in members {
        let id = member.get("deviceId").as_str()?;
        let node = stilra_network_api::zerotier::parse_node_id(id)?;
        if !seen.insert(node) {
            return None;
        }
        if member.has("networkId") && member.get("networkId").as_str()? != network {
            return None;
        }
        if !member.get("authorized").as_bool()? {
            continue;
        }
        if id.eq_ignore_ascii_case(local) {
            included = true;
        } else {
            devices.push(device(id, member)?);
        }
    }
    included.then_some((updated, devices))
}

fn device(id: &str, member: &Value) -> Option<Device> {
    let name = member.get("name").s().trim();
    let id = id.to_ascii_lowercase();
    let name = if name.is_empty() || name.contains(char::is_control) {
        &id
    } else {
        name
    };
    let Value::List(values) = member.get("addresses") else {
        return None;
    };
    let addresses = values
        .iter()
        .map(|value| Some(value.as_str()?.parse::<IpAddr>().ok()?.to_string()))
        .collect::<Option<Vec<_>>>()?;
    Some(Device {
        name: name.into(),
        id,
        addresses,
        ..Device::default()
    })
}
