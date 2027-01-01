#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::{Health, members, parse as status, rtnl::Neighbor};

struct Cache {
    entries: Option<Vec<Seen>>,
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

    fn run(&mut self, _: &str, _: &[&str]) -> Option<Vec<u8>> {
        panic!("neighbors are read in process, not by a subprocess")
    }

    fn neighbors(&mut self, devices: &[&str]) -> Option<Vec<Seen>> {
        self.reads += 1;
        assert!(devices.iter().all(|dev| dev.starts_with("zt")));
        self.entries.clone()
    }
}

fn seen(dev: &str, ip: &str, state: u16, mac: [u8; 6]) -> Seen {
    Seen {
        dev: dev.into(),
        neighbor: Neighbor {
            index: 1,
            ip: ip.parse().unwrap(),
            mac,
            state,
        },
    }
}

const OK: [u8; 6] = [0x02, 0x01, 0x02, 0x03, 0x04, 0x05];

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
        entries: Some(vec![
            seen(
                "zt1",
                "fd00::2",
                DELAY,
                [0x00, 0x01, 0x02, 0x03, 0x04, 0x05],
            ),
            seen("zt1", "10.1.0.45", REACHABLE, OK),
            seen("zt1", "10.1.0.45", STALE, OK),
            seen("zt1", "10.1.0.138", PROBE, OK),
            seen("zt1", "fd00::1", STALE, OK),
            seen("zt1", "10.1.0.2", 0x20, OK),
            seen("zt1", "10.1.0.3", 0x01, OK),
            seen("zt1", "10.1.0.4", REACHABLE, [0; 6]),
            seen("zt1", "10.1.0.5", STALE, [0x03, 1, 2, 3, 4, 5]),
            seen("zt1", "ff02::1", STALE, OK),
            seen("zt1", "169.254.1.1", STALE, OK),
            seen("zt1", "fe80::1", STALE, OK),
            seen("zt11", "10.2.0.3", PROBE, OK),
            seen("eth0", "10.3.0.5", STALE, OK),
        ]),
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
        entries: None,
        reads: 0,
    };
    attach(&mut cache, &mut snapshot);
    assert_eq!(snapshot.networks[0].neighbors, None);
    cache.entries = Some(vec![]);
    attach(&mut cache, &mut snapshot);
    assert_eq!(snapshot.networks[0].neighbors, Some(vec![]));
    snapshot.networks[0].neighbors = None;
    members::attach(&mut snapshot, |id| cache.directory(id));
    attach(&mut cache, &mut snapshot);
    assert_eq!(cache.reads, 2);
    assert_eq!(snapshot.networks[0].devices, Some(vec![]));
    assert_eq!(snapshot.networks[0].neighbors, None);
}
