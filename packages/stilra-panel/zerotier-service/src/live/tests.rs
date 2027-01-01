#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use crate::{
    Reach, Smb, Source, Via,
    metrics::{Peer as Counters, Unavailable},
    rtnl::{Neighbor, STALE, Seen},
};
use std::{path::PathBuf, time::Duration};

const NWID: &str = "8056c2e21c000001";
const LOCAL: u64 = 0x1111111111;
const ANN: u64 = 0x2222222222;
const BOB: u64 = 0x3333333333;
const CAROL: u64 = 0x4444444444;

fn nwid() -> u64 {
    mac::network(NWID).unwrap()
}

fn network() -> Network {
    Network {
        id: NWID.into(),
        connected: true,
        interface: Some("zt1".into()),
        addresses: vec!["10.1.0.1".into()],
        ..Network::default()
    }
}

fn seen(node: u64, ip: &str) -> Seen {
    Seen {
        dev: "zt1".into(),
        neighbor: Neighbor {
            index: 1,
            ip: ip.parse().unwrap(),
            mac: stilra_network_api::zerotier::mac(node, nwid()),
            state: STALE,
        },
    }
}

#[derive(Default)]
struct Fake {
    neighbors: Option<Vec<Seen>>,
    metrics: Option<Metrics>,
    reach: HashMap<IpAddr, Reach>,
    names: HashMap<IpAddr, (String, Via)>,
    probed: Vec<Vec<IpAddr>>,
    asked: Vec<Vec<IpAddr>>,
}

impl Client for Fake {
    fn status(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn directory(&mut self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn run(&mut self, _: &str, _: &[&str]) -> Option<Vec<u8>> {
        panic!("a live refresh never spawns a process")
    }

    fn metrics(&mut self) -> Result<Metrics, Unavailable> {
        self.metrics.clone().ok_or(Unavailable::Missing)
    }

    fn neighbors(&mut self, devices: &[&str]) -> Option<Vec<Seen>> {
        assert_eq!(devices, ["zt1"]);
        self.neighbors.clone()
    }

    fn probe(&mut self, targets: &[IpAddr]) -> Vec<Reach> {
        self.probed.push(targets.to_vec());
        targets
            .iter()
            .map(|ip| {
                self.reach.get(ip).copied().unwrap_or(Reach {
                    smb: Smb::Silent,
                    rtt_ms: None,
                })
            })
            .collect()
    }

    fn lookup(&mut self, targets: &[IpAddr]) -> Vec<Option<(String, Via)>> {
        self.asked.push(targets.to_vec());
        targets
            .iter()
            .map(|ip| self.names.get(ip).cloned())
            .collect()
    }
}

fn counters(alive: u32, dead: u32, sum: u64, count: u64) -> Counters {
    Counters {
        alive,
        dead,
        latency_sum: sum,
        latency_count: count,
        received: 0,
    }
}

fn metrics(entries: &[(u64, Counters)]) -> Metrics {
    Metrics {
        peers: entries.iter().copied().collect(),
    }
}

fn nicknames(entries: &[(&str, &str)]) -> Nicknames {
    let file: PathBuf = std::env::temp_dir().join(format!(
        "stilra-live-{}-{}",
        std::process::id(),
        entries.len() + entries.first().map_or(0, |e| e.1.len())
    ));
    let mut nicknames = Nicknames::at(Some(file.clone()));
    for (id, name) in entries {
        nicknames.set(id, Some(name)).unwrap();
    }
    let _ = std::fs::remove_file(file);
    nicknames
}

fn allowed() -> Live {
    Live {
        probing: true,
        ..Live::default()
    }
}

fn local() -> Option<&'static str> {
    Some("1111111111")
}

fn standard() -> Fake {
    Fake {
        neighbors: Some(vec![
            seen(ANN, "10.1.0.2"),
            seen(BOB, "10.1.0.3"),
            seen(CAROL, "10.1.0.4"),
        ]),
        metrics: Some(metrics(&[
            (ANN, counters(2, 0, 100, 10)),
            (BOB, counters(0, 3, 0, 0)),
        ])),
        ..Fake::default()
    }
}

#[test]
fn members_are_decoded_from_neighbor_macs_and_roots_controllers_and_strangers_are_excluded() {
    let mut fake = standard();
    let controller = nwid() >> 24;
    let mut entries = fake.neighbors.take().unwrap();
    entries.push(seen(LOCAL, "10.1.0.1"));
    entries.push(seen(controller, "10.1.0.9"));
    let mut foreign = seen(0x5555555555, "10.1.0.5");
    foreign.neighbor.mac[0] ^= 0x04;
    entries.push(foreign);
    entries.push(Seen {
        dev: "eth0".into(),
        ..seen(0x6666666666, "192.168.1.5")
    });
    fake.neighbors = Some(entries);
    let peers = allowed()
        .peers(
            &mut fake,
            &network(),
            local(),
            &Nicknames::default(),
            Moment::now(),
        )
        .unwrap();
    let ids: Vec<_> = peers.list.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids.len(), 3, "{ids:?}");
    assert!(
        ids.iter()
            .all(|id| ["2222222222", "3333333333", "4444444444"].contains(id))
    );
}

#[test]
fn presence_comes_from_path_counters_and_missing_metrics_never_mean_offline() {
    let mut live = allowed();
    let mut fake = standard();
    let peers = live
        .peers(
            &mut fake,
            &network(),
            local(),
            &Nicknames::default(),
            Moment::now(),
        )
        .unwrap();
    let by = |id: &str| peers.list.iter().find(|p| p.id == id).unwrap();
    assert_eq!(by("2222222222").presence, Presence::Online);
    assert_eq!(by("3333333333").presence, Presence::Unreachable);
    assert_eq!(by("4444444444").presence, Presence::Unknown, "never talked");
    assert!(peers.metrics);

    fake.metrics = None;
    let peers = allowed()
        .peers(
            &mut fake,
            &network(),
            local(),
            &Nicknames::default(),
            Moment::now(),
        )
        .unwrap();
    assert!(!peers.metrics);
    assert!(
        peers
            .list
            .iter()
            .all(|p| p.presence == Presence::Unknown && p.latency_ms.is_none())
    );
}

#[test]
fn latency_follows_new_samples_survives_quiet_ticks_and_clears_when_unreachable() {
    let mut live = allowed();
    let mut fake = standard();
    let now = Moment::now();
    let first = live
        .peers(&mut fake, &network(), local(), &Nicknames::default(), now)
        .unwrap();
    assert_eq!(
        first
            .list
            .iter()
            .find(|p| p.id == "2222222222")
            .unwrap()
            .latency_ms,
        Some(10)
    );

    // Next sample window: 5 new samples totalling 100 ms.
    fake.metrics = Some(metrics(&[(ANN, counters(2, 0, 200, 15))]));
    let second = live
        .peers(&mut fake, &network(), local(), &Nicknames::default(), now)
        .unwrap();
    assert_eq!(
        second
            .list
            .iter()
            .find(|p| p.id == "2222222222")
            .unwrap()
            .latency_ms,
        Some(20)
    );

    // No new samples: the last reading stays instead of flickering away.
    fake.metrics = Some(metrics(&[(ANN, counters(2, 0, 200, 15))]));
    let third = live
        .peers(&mut fake, &network(), local(), &Nicknames::default(), now)
        .unwrap();
    assert_eq!(
        third
            .list
            .iter()
            .find(|p| p.id == "2222222222")
            .unwrap()
            .latency_ms,
        Some(20)
    );

    fake.metrics = Some(metrics(&[(ANN, counters(0, 2, 200, 15))]));
    let gone = live
        .peers(&mut fake, &network(), local(), &Nicknames::default(), now)
        .unwrap();
    let ann = gone.list.iter().find(|p| p.id == "2222222222").unwrap();
    assert_eq!(
        (ann.presence, ann.latency_ms),
        (Presence::Unreachable, None)
    );

    // Re-add ANN online, then remove ANN from the network's member list: latency must be pruned.
    fake.metrics = Some(metrics(&[(ANN, counters(2, 0, 250, 20))]));
    live.peers(&mut fake, &network(), local(), &Nicknames::default(), now)
        .unwrap();
    assert!(live.latency.contains_key(&ANN));

    fake.neighbors = Some(Vec::new());
    live.peers(&mut fake, &network(), local(), &Nicknames::default(), now)
        .unwrap();
    assert!(!live.latency.contains_key(&ANN));
}

#[test]
fn every_member_is_probed_once_per_refresh_and_results_attach_to_the_right_device() {
    let mut fake = standard();
    fake.reach.insert(
        "10.1.0.3".parse().unwrap(),
        Reach {
            smb: Smb::Open,
            rtt_ms: Some(31),
        },
    );
    fake.reach.insert(
        "10.1.0.2".parse().unwrap(),
        Reach {
            smb: Smb::Closed,
            rtt_ms: Some(12),
        },
    );
    let peers = allowed()
        .peers(
            &mut fake,
            &network(),
            local(),
            &Nicknames::default(),
            Moment::now(),
        )
        .unwrap();
    assert_eq!(fake.probed.len(), 1);
    assert_eq!(fake.probed[0].len(), 3);
    let by = |id: &str| peers.list.iter().find(|p| p.id == id).unwrap().reach;
    assert_eq!(by("3333333333").unwrap().smb, Smb::Open);
    assert_eq!(by("2222222222").unwrap().smb, Smb::Closed);
    assert_eq!(by("4444444444").unwrap().smb, Smb::Silent);
}

mod names;
