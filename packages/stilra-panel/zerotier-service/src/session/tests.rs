#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use crate::{
    Reach, Smb, Source, Via,
    metrics::{Metrics, Peer as Counters, Unavailable},
    rtnl::{Neighbor, STALE, Seen},
};
use std::net::IpAddr;

const NWID: &str = "8056c2e21c000001";
const ANN: u64 = 0x2222222222;

#[derive(Default)]
struct Counts {
    spawns: usize,
    neighbors: usize,
    metrics: usize,
    probes: usize,
    lookups: usize,
}

#[derive(Default)]
struct Box_ {
    counts: Counts,
}

impl Client for Box_ {
    fn status(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn directory(&mut self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn run(&mut self, program: &str, args: &[&str]) -> Option<Vec<u8>> {
        self.counts.spawns += 1;
        match (program, args) {
            ("systemctl", ["--system", "--no-pager", "show", _, unit]) => (*unit == "zerotierone.service")
                .then(|| b"LoadState=loaded\nUnitFileState=enabled\nActiveState=active\n".to_vec()),
            ("zerotier-cli", ["-j", "info"]) => Some(br#"{"address":"1111111111","online":true}"#.to_vec()),
            ("zerotier-cli", ["-j", "listnetworks"]) => Some(
                format!(r#"[{{"nwid":"{NWID}","status":"OK","name":"Studio","portDeviceName":"zt1","assignedAddresses":["10.1.0.1/24"]}}]"#).into_bytes(),
            ),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn metrics(&mut self) -> Result<Metrics, Unavailable> {
        self.counts.metrics += 1;
        let counters = Counters {
            alive: 1,
            dead: 0,
            latency_sum: 40,
            latency_count: 4,
            received: 0,
        };
        Ok(Metrics {
            peers: [(ANN, counters)].into(),
        })
    }

    fn neighbors(&mut self, _: &[&str]) -> Option<Vec<Seen>> {
        self.counts.neighbors += 1;
        let nwid = crate::mac::network(NWID).unwrap();
        Some(vec![Seen {
            dev: "zt1".into(),
            neighbor: Neighbor {
                index: 1,
                ip: "10.1.0.2".parse().unwrap(),
                mac: stilra_network_api::zerotier::mac(ANN, nwid),
                state: STALE,
            },
        }])
    }

    fn probe(&mut self, targets: &[IpAddr]) -> Vec<Reach> {
        self.counts.probes += 1;
        targets
            .iter()
            .map(|_| Reach {
                smb: Smb::Open,
                rtt_ms: Some(3),
            })
            .collect()
    }

    fn lookup(&mut self, targets: &[IpAddr]) -> Vec<Option<(String, Via)>> {
        self.counts.lookups += 1;
        targets
            .iter()
            .map(|_| Some(("ann-pc".into(), Via::NetBios)))
            .collect()
    }
}

struct Run {
    session: Session<Box_>,
    published: Vec<Snapshot>,
    now: Moment,
}

impl Run {
    fn new() -> Self {
        let mut session = Session::new(Box_::default(), Nicknames::at(None));
        let first = session.start();
        Self {
            session,
            published: vec![first],
            now: Moment::now(),
        }
    }

    fn command(&mut self, command: Command) -> &mut Self {
        let mut sink = Vec::new();
        self.session.command(command, self.now, &mut |s| {
            sink.push(s);
            true
        });
        self.published.extend(sink);
        self
    }

    fn advance(&mut self, by: Duration) -> &mut Self {
        self.now += by;
        let mut sink = Vec::new();
        self.session.due(self.now, &mut |s| {
            sink.push(s);
            true
        });
        self.published.extend(sink);
        self
    }

    fn counts(&self) -> &Counts {
        &self.session.client.counts
    }

    fn probing(&mut self) -> &mut Self {
        self.command(Command::Probing(true))
    }

    fn members(&mut self) -> &mut Self {
        self.command(Command::Watch(Watch::Members(NWID.into())))
    }

    fn peers(&self) -> Option<&crate::Peers> {
        self.session.current.networks.first()?.peers.as_ref()
    }
}

fn nothing_live(run: &Run) -> bool {
    let c = run.counts();
    c.probes == 0 && c.lookups == 0 && c.metrics == 0
}

#[test]
fn closed_means_no_timer_no_probe_no_lookup_and_no_process() {
    let mut run = Run::new();
    let spawns = run.counts().spawns;
    assert!(run.session.deadline().is_none());
    assert!(!run.session.wants_links());
    run.session.event(run.now);
    assert!(
        run.session.deadline().is_none(),
        "events are ignored while closed"
    );
    for _ in 0..1000 {
        run.advance(Duration::from_secs(2));
    }
    assert_eq!(run.counts().spawns, spawns);
    assert!(nothing_live(&run) && run.counts().neighbors == 1);
    assert_eq!(run.published.len(), 1, "nothing was published");
}

#[test]
fn open_off_the_member_list_reads_once_and_then_only_reacts_to_events() {
    let mut run = Run::new();
    run.command(Command::Watch(Watch::Open));
    assert!(run.session.wants_links());
    assert!(
        run.session.deadline().is_none(),
        "no timer on the network list"
    );
    let spawns = run.counts().spawns;
    for _ in 0..100 {
        run.advance(Duration::from_secs(2));
    }
    assert_eq!(run.counts().spawns, spawns);
    assert!(nothing_live(&run), "no probes off the member list");
    assert!(run.peers().is_none());

    run.session.event(run.now);
    let due = run.session.deadline().unwrap();
    assert_eq!(due, run.now + SETTLE);
    run.session.event(run.now + Duration::from_millis(100));
    assert_eq!(
        run.session.deadline(),
        Some(due),
        "a burst settles into one refresh"
    );
    run.advance(SETTLE);
    assert!(run.counts().spawns > spawns, "one refresh read");
    assert!(run.session.deadline().is_none());
    assert!(nothing_live(&run));
}

#[test]
fn the_member_list_refreshes_every_two_seconds_without_spawning() {
    let mut run = Run::new();
    run.probing();
    run.members();
    let spawns = run.counts().spawns;
    assert_eq!(run.session.deadline(), Some(run.now + TICK));
    assert!(
        run.peers().is_some(),
        "the first view is populated immediately"
    );
    let probes = run.counts().probes;

    run.advance(Duration::from_millis(1999));
    assert_eq!(run.counts().probes, probes, "not before two seconds");
    run.advance(Duration::from_millis(1));
    assert_eq!(run.counts().probes, probes + 1);
    let next = run.session.deadline().unwrap();
    assert!(next >= run.now + MIN_GAP && next <= run.now + TICK + MIN_GAP);

    for _ in 0..10 {
        run.advance(TICK);
    }
    assert_eq!(run.counts().spawns, spawns, "ticks read no process");
    assert!(run.counts().probes >= probes + 10);
    assert!(run.counts().metrics >= 10);
}

#[test]
fn a_member_list_rereads_service_state_only_every_half_minute() {
    let mut run = Run::new();
    run.probing();
    run.members();
    let spawns = run.counts().spawns;
    for _ in 0..14 {
        run.advance(TICK);
    }
    assert_eq!(run.counts().spawns, spawns, "28 s");
    for _ in 0..3 {
        run.advance(TICK);
    }
    assert!(run.counts().spawns > spawns, "one full read after 30 s");
    let after = run.counts().spawns;
    run.advance(TICK);
    assert_eq!(run.counts().spawns, after);
}

#[test]
fn leaving_the_member_list_stops_everything_and_drops_the_data() {
    for leave in [Watch::Open, Watch::Closed] {
        let mut run = Run::new();
        run.probing();
        run.members();
        assert!(run.peers().is_some());
        run.command(Command::Watch(leave.clone()));
        assert!(run.session.deadline().is_none(), "{leave:?}");
        assert!(run.peers().is_none());
        let before = (
            run.counts().probes,
            run.counts().lookups,
            run.counts().metrics,
        );
        for _ in 0..50 {
            run.advance(TICK);
        }
        assert_eq!(
            (
                run.counts().probes,
                run.counts().lookups,
                run.counts().metrics
            ),
            before
        );
        assert_eq!(run.session.wants_links(), leave == Watch::Open);
    }
}

#[test]
fn moving_between_networks_refreshes_without_a_process_and_reentry_restarts_the_clock() {
    let mut run = Run::new();
    run.probing();
    run.command(Command::Watch(Watch::Open));
    let spawns = run.counts().spawns;
    run.members();
    assert_eq!(
        run.counts().spawns,
        spawns,
        "open to members reads no process"
    );
    run.command(Command::Watch(Watch::Members("0000000000000000".into())));
    assert!(run.peers().is_none(), "no such network, no list");
    run.members();
    assert!(run.peers().is_some());
    run.command(Command::Watch(Watch::Members(NWID.into())));
    assert_eq!(
        run.session.deadline(),
        Some(run.now + TICK),
        "same view is a no-op"
    );
}

mod nicknames;
mod probing;
mod units;

#[test]
fn overlapping_settle_full_and_tick_collect_one_reading() {
    let mut run = Run::new();
    run.probing();
    run.members();
    run.session.event(run.now);
    let readings = run.counts().metrics;
    run.advance(FULL);
    assert_eq!(run.counts().metrics, readings + 1);
    assert!(run.session.deadline().unwrap() >= run.now + TICK);
    run.advance(TICK);
    assert_eq!(run.counts().metrics, readings + 2);
}
