//! Passive observations only. The kernel's neighbor cache is not a membership list.
use std::{collections::BTreeSet, net::IpAddr};

use super::{Network, Snapshot, local::Client};
use stilra_json::{Value, parse};

fn mac(raw: &str) -> Option<[u8; 6]> {
    let mut bytes = [0; 6];
    let mut fields = raw.split(':');
    for byte in &mut bytes {
        let field = fields.next()?;
        if field.len() != 2 || !field.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *byte = u8::from_str_radix(field, 16).ok()?;
    }
    (fields.next().is_none() && bytes[0] & 1 == 0 && bytes != [0; 6]).then_some(bytes)
}

pub(super) fn attach(client: &mut impl Client, snapshot: &mut Snapshot) {
    let mut pending = snapshot
        .networks
        .iter_mut()
        .filter(|n| n.connected && n.devices.is_none() && n.interface.is_some())
        .peekable();
    if pending.peek().is_none() {
        return;
    }
    // One bounded, unprivileged cache read across all joined networks.
    let Some(Value::List(entries)) = client
        .run("ip", &["-j", "neigh", "show"])
        .and_then(|bytes| parse(&bytes).ok())
    else {
        return;
    };
    for network in pending {
        let addresses: BTreeSet<_> = entries
            .iter()
            .filter_map(|entry| observed(network, entry))
            .collect();
        network.neighbors = Some(addresses.into_iter().map(|ip| ip.to_string()).collect());
    }
}

fn observed(network: &Network, entry: &Value) -> Option<IpAddr> {
    if entry.get("dev").as_str()? != network.interface.as_deref()? {
        return None;
    }
    let [state] = entry.get("state").items() else {
        return None;
    };
    if !matches!(state.s(), "REACHABLE" | "STALE" | "DELAY" | "PROBE") {
        return None;
    }
    mac(entry.get("lladdr").s())?;
    let ip: IpAddr = entry.get("dst").as_str()?.parse().ok()?;
    if ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_loopback()
        || network.addresses.contains(&ip.to_string())
    {
        return None;
    }
    match ip {
        IpAddr::V4(v4) if v4.is_broadcast() || v4.is_link_local() || v4.octets()[0] == 0 => None,
        IpAddr::V6(v6) if v6.is_unicast_link_local() || v6.to_ipv4_mapped().is_some() => None,
        _ => Some(ip),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zerotier::{Health, members, parse as status};

    struct Cache {
        output: Option<&'static [u8]>,
        reads: usize,
    }

    impl Client for Cache {
        fn status(&mut self) -> Option<Vec<u8>> {
            panic!("unexpected status request")
        }

        fn directory(&mut self, _: &str) -> Option<Vec<u8>> {
            Some(
                br#"{"networkId":"0123456789abcdef","updatedAt":1,
                "members":[{"deviceId":"0123456789","authorized":true}]}"#
                    .to_vec(),
            )
        }

        fn run(&mut self, program: &str, args: &[&str]) -> Option<Vec<u8>> {
            assert_eq!(program, "ip");
            assert_eq!(args, ["-j", "neigh", "show"]);
            self.reads += 1;
            self.output.map(<[u8]>::to_vec)
        }
    }

    #[test]
    fn one_cache_read_separates_networks_and_omits_local_unresolved_and_invalid_entries() {
        let networks = status::networks(
            br#"[
            {"nwid":"0123456789abcdef","status":"OK","portDeviceName":"zt1",
             "assignedAddresses":["10.1.0.138/24","fd00::1/64"]},
            {"nwid":"0123456789abcdee","status":"OK","portDeviceName":"zt11"},
            {"nwid":"0123456789abcded","status":"ACCESS_DENIED","portDeviceName":"zt3"},
            {"nwid":"0123456789abcdec","status":"OK"}
        ]"#,
            Health::Online,
        )
        .unwrap();
        let mut snapshot = Snapshot {
            networks,
            ..Snapshot::default()
        };
        let mut cache = Cache {
            output: Some(
                br#"[
            {"dev":"zt1","dst":"fd00::2","state":["DELAY"],"lladdr":"00:01:02:03:04:05"},
            {"dev":"zt1","dst":"10.1.0.45","state":["REACHABLE"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"zt1","dst":"10.1.0.45","state":["STALE"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"zt1","dst":"10.1.0.138","state":["PROBE"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"zt1","dst":"fd00::1","state":["STALE"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"zt1","dst":"10.1.0.2","state":["FAILED"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"zt1","dst":"10.1.0.3","state":["INCOMPLETE"]},
            {"dev":"zt1","dst":"10.1.0.4","state":["REACHABLE"],"lladdr":"00:00:00:00:00:00"},
            {"dev":"zt1","dst":"10.1.0.5","state":["STALE"],"lladdr":"broken"},
            {"dev":"zt1","dst":"ff02::1","state":["STALE"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"zt1","dst":"not-ip","state":["STALE"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"zt11","dst":"10.2.0.3","state":["PROBE"],"lladdr":"02:01:02:03:04:05"},
            {"dev":"eth0","dst":"10.3.0.5","state":["STALE"],"lladdr":"02:01:02:03:04:05"}
        ]"#,
            ),
            reads: 0,
        };
        attach(&mut cache, &mut snapshot);
        assert_eq!(cache.reads, 1);
        let networks = snapshot.networks;
        assert_eq!(
            networks[0].neighbors.as_ref().unwrap(),
            &["10.1.0.45", "fd00::2"]
        );
        assert_eq!(networks[1].neighbors.as_ref().unwrap(), &["10.2.0.3"]);
        assert!(networks[2].neighbors.is_none() && networks[3].neighbors.is_none());
        assert!(
            networks
                .iter()
                .all(|n| n.devices.is_none() && n.members_updated_at.is_none())
        );
    }

    #[test]
    fn socket_networks_distinguish_empty_missing_and_directory_backed_results() {
        let (_, id, networks) = status::status(
            br#"{
            "info":{"address":"0123456789","online":true},
            "networks":[{"nwid":"0123456789abcdef","status":"OK","portDeviceName":"zt1"}]
        }"#,
        )
        .unwrap();
        let mut snapshot = Snapshot {
            networks,
            device_id: Some(id),
            ..Snapshot::default()
        };
        let mut cache = Cache {
            output: None,
            reads: 0,
        };
        attach(&mut cache, &mut snapshot);
        assert_eq!(snapshot.networks[0].neighbors, None);
        cache.output = Some(b"[]");
        attach(&mut cache, &mut snapshot);
        assert_eq!(snapshot.networks[0].neighbors, Some(vec![]));
        snapshot.networks[0].neighbors = None;
        members::attach(&mut cache, &mut snapshot);
        attach(&mut cache, &mut snapshot);
        assert_eq!(cache.reads, 2);
        assert_eq!(snapshot.networks[0].devices, Some(vec![]));
        assert_eq!(snapshot.networks[0].neighbors, None);
    }
}
