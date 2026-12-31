//! Entry points for `hot_paths` microbenchmarks and `CountingAlloc` tests.

use std::{fmt::Write as _, net::IpAddr};

use super::{
    Network,
    clock::Moment,
    live::Live,
    local::Client,
    mac,
    metrics::{self, Metrics, Unavailable},
    neighbors,
    nicknames::Nicknames,
    parse,
    rtnl::{Neighbor, REACHABLE, Seen},
};

pub struct BenchFixture {
    metrics_prom: Vec<u8>,
    status_json: Vec<u8>,
    network: Network,
    neighbors: Vec<Seen>,
    nicknames: Nicknames,
    lookup_ids: Vec<String>,
    live: Live,
    metrics_parsed: Metrics,
}

fn build_status_json() -> Vec<u8> {
    let mut status =
        String::from("{\"info\":{\"address\":\"0000000001\",\"online\":true},\"networks\":[");
    for i in 0..16 {
        if i > 0 {
            status.push(',');
        }

        if write!(
            status,
            "{{\"nwid\":\"8056c2e21c00{:04x}\",\"name\":\"Net {i}\",\"status\":\"OK\",\"portDeviceName\":\"zt{i}\",\"assignedAddresses\":[\"10.147.{i}.1/24\"]}}",
            i + 1
        )
        .is_err()
        {
            break;
        }
    }

    status.push_str("]}");
    status.into_bytes()
}

fn load_nicknames(text: &str) -> Nicknames {
    let dir = std::env::temp_dir().join(format!("stilra-zt-bench-{}", std::process::id()));
    let _created = std::fs::create_dir_all(&dir).is_ok();
    let nick_file = dir.join("nicknames");
    let _wrote = std::fs::write(&nick_file, text).is_ok();
    let nicknames = Nicknames::at(Some(nick_file));
    let _removed = std::fs::remove_dir_all(&dir).is_ok();
    nicknames
}

fn append_peer_metrics(prom: &mut String, id: &str, i: usize) -> bool {
    writeln!(
        prom,
        "zt_peer_latency_sum{{node_id=\"{id}\"}} {}",
        200 + i * 7
    )
    .is_ok()
        && writeln!(prom, "zt_peer_latency_count{{node_id=\"{id}\"}} {}", 10 + i).is_ok()
        && writeln!(
            prom,
            "zt_peer_latency_bucket{{node_id=\"{id}\",le=\"10\"}} 5"
        )
        .is_ok()
        && writeln!(
            prom,
            "zt_peer_path_count{{node_id=\"{id}\",status=\"dead\"}} 0"
        )
        .is_ok()
        && writeln!(
            prom,
            "zt_peer_path_count{{node_id=\"{id}\",status=\"alive\"}} 2"
        )
        .is_ok()
        && writeln!(
            prom,
            "zt_peer_packets{{node_id=\"{id}\",direction=\"rx\"}} {}",
            100 + i
        )
        .is_ok()
        && writeln!(
            prom,
            "zt_peer_packets{{direction=\"tx\",node_id=\"{id}\"}} {}",
            200 + i
        )
        .is_ok()
}

impl BenchFixture {
    pub fn new(peer_count: usize) -> Self {
        let nwid_str = "8056c2e21c000001";
        let nwid = mac::network(nwid_str).unwrap_or(0);

        let mut prom = String::with_capacity(peer_count * 512);
        prom.push_str("# HELP zt_packet ZeroTier packet type counts\n");
        prom.push_str("# TYPE zt_packet counter\n");
        prom.push_str("zt_packet{direction=\"tx\",packet_type=\"hello\"} 290\n");
        prom.push_str("zt_num_networks 4\n");
        prom.push_str(
            "zt_network_packets{accepted=\"yes\",direction=\"rx\",network_id=\"8056c2e21c000001\"} 6340\n",
        );
        let mut neighbors_vec = Vec::with_capacity(peer_count);
        let mut lookup_ids = Vec::with_capacity(peer_count);
        let mut nick_text = String::new();

        for i in 0..peer_count {
            let node = 0x0010_0000_0001_u64 + i as u64;
            let id = format!("{node:010x}");
            lookup_ids.push(format!("{node:010X}"));
            if i % 2 == 0 && writeln!(nick_text, "{id}\tDevice {i}").is_err() {
                break;
            }
            if !append_peer_metrics(&mut prom, &id, i) {
                break;
            }

            let ip = IpAddr::from([10, 147, (i / 250) as u8, (i % 250 + 2) as u8]);
            let mac_addr = stilra_network_api::zerotier::mac(node, nwid);
            neighbors_vec.push(Seen {
                dev: "zt0".into(),
                neighbor: Neighbor {
                    index: 7,
                    ip,
                    mac: mac_addr,
                    state: REACHABLE,
                },
            });
        }

        let network = Network {
            id: nwid_str.into(),
            name: "Home Lab".into(),
            status: "Authorized".into(),
            connected: true,
            addresses: vec!["10.147.0.1".into()],
            interface: Some("zt0".into()),
            ..Network::default()
        };

        let metrics_prom = prom.into_bytes();
        let metrics_parsed = metrics::parse(&metrics_prom).unwrap_or_default();

        Self {
            metrics_prom,
            status_json: build_status_json(),
            network,
            neighbors: neighbors_vec,
            nicknames: load_nicknames(&nick_text),
            lookup_ids,
            live: Live::default(),
            metrics_parsed,
        }
    }

    pub fn bench_metrics_parse(&self) -> usize {
        metrics::parse(&self.metrics_prom)
            .map(|m| m.peers.len())
            .unwrap_or(0)
    }

    pub fn bench_nicknames_lookup(&self) -> usize {
        let mut hits = 0usize;
        for id in &self.lookup_ids {
            if self.nicknames.get(id).is_some() {
                hits += 1;
            }
        }
        hits
    }

    pub fn bench_neighbors_usable(&self) -> usize {
        let mut count = 0usize;
        for seen in &self.neighbors {
            if neighbors::usable(&self.network, seen).is_some() {
                count += 1;
            }
        }
        count
    }

    pub fn bench_parse_status(&self) -> usize {
        parse::status(&self.status_json)
            .map(|(_, _, nets)| nets.len())
            .unwrap_or(0)
    }

    pub fn bench_live_peers(&mut self) -> usize {
        struct BenchClient<'a> {
            neighbors: &'a [Seen],
            metrics: &'a Metrics,
        }
        impl Client for BenchClient<'_> {
            fn status(&mut self) -> Option<Vec<u8>> {
                None
            }
            fn directory(&mut self, _network_id: &str) -> Option<Vec<u8>> {
                None
            }
            fn run(&mut self, _program: &str, _args: &[&str]) -> Option<Vec<u8>> {
                None
            }
            fn metrics(&mut self) -> Result<Metrics, Unavailable> {
                Ok(self.metrics.clone())
            }
            fn neighbors(&mut self, _devices: &[&str]) -> Option<Vec<Seen>> {
                Some(self.neighbors.to_vec())
            }
        }
        let mut client = BenchClient {
            neighbors: &self.neighbors,
            metrics: &self.metrics_parsed,
        };
        self.live
            .peers(
                &mut client,
                &self.network,
                Some("0000000001"),
                &self.nicknames,
                Moment::now(),
            )
            .map(|p| p.list.len())
            .unwrap_or(0)
    }
}
