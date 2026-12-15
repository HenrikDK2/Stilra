//! The client against a scripted NetworkManager on a private bus.

use super::fixture::{Config, Connection, Fixture, UUID_WIRED, string};
use crate::{ActiveNetworks, Identity, Mac, NeighborTable, Network};
use std::{collections::VecDeque, os::fd::AsFd};
use stilra_dbus::{
    Message, Value,
    testing::{ScriptedPeer, TestBus},
};
use stilra_sys::event::{Poll, Timer};

const CLIENT: u64 = 1;
const DAEMON: u64 = 2;
const TIMEOUT: u64 = 3;
const IP4_CONFIG: &str = "/org/freedesktop/NetworkManager/IP4Config/2";
const WIFI_DEVICE: &str = "/org/freedesktop/NetworkManager/Devices/2";

struct Setup {
    network: Network,
    client: ScriptedPeer,
    pending: VecDeque<Message>,
    poll: Poll,
    _timer: Timer,
}

impl Setup {
    fn new(bus: &TestBus) -> Self {
        let mut client = bus.peer();
        let network = Network::attach(&mut client.bus).unwrap();
        let poll = Poll::new().unwrap();
        poll.watch(client.bus.as_fd(), CLIENT).unwrap();
        let timer = Timer::registered(&poll, TIMEOUT).unwrap();
        timer.set(5_000_000_000).unwrap();

        Self {
            network,
            client,
            pending: VecDeque::new(),
            poll,
            _timer: timer,
        }
    }

    /// Serve the daemon and the client until a dispatch satisfies `done`.
    /// Returns what `identity_changed` said for that dispatch.
    fn run(&mut self, daemon: &mut Option<Daemon>, done: impl Fn(&Network, bool) -> bool) -> bool {
        loop {
            if let Some(changed) = self.dispatch_pending(&done) {
                return changed;
            }

            match self.poll.wait().unwrap() {
                TIMEOUT => panic!("private bus did not complete"),
                DAEMON => daemon.as_mut().unwrap().serve(),
                _ => self.pending.extend(self.client.bus.poll_read().unwrap()),
            }
        }
    }

    fn dispatch_pending(&mut self, done: &impl Fn(&Network, bool) -> bool) -> Option<bool> {
        while let Some(mut message) = self.pending.pop_front() {
            let bus = &mut self.client.bus;

            if self.network.dispatch(bus, &mut message).unwrap() {
                let changed = self.network.identity_changed();

                if done(&self.network, changed) {
                    return Some(changed);
                }
            }
        }

        None
    }
}

struct Daemon {
    peer: ScriptedPeer,
    fixture: Fixture,
}

impl Daemon {
    fn start(bus: &TestBus, poll: &Poll, fixture: Fixture) -> Self {
        let mut peer = bus.peer();
        let serial = peer.bus.request_name(crate::NM, 0).unwrap();
        peer.reply(serial);
        poll.watch(peer.bus.as_fd(), DAEMON).unwrap();

        Self { peer, fixture }
    }

    fn serve(&mut self) {
        for call in self.peer.bus.poll_read().unwrap() {
            if let Some(reply) = self.fixture.objects.reply(&call) {
                self.peer.bus.send(reply).unwrap();
            }
        }
    }
}

fn ethernet() -> Fixture {
    let mut fixture = Fixture::new();
    let mut connection = Connection::new(2, UUID_WIRED, "802-3-ethernet", "enp4s0");
    connection.ip4 = Some(Config {
        addresses: vec![("192.168.0.146", 24)],
        routes: vec![],
        gateway: "192.168.0.1",
    });
    fixture.connection(connection);
    fixture.put(WIFI_DEVICE, crate::WIFI, [("LastScan", Value::I64(1))]);

    fixture
}

fn table(mac: &str) -> NeighborTable {
    NeighborTable::from_arp(&format!(
        "h h h h h h\n192.168.0.1 0x1 0x2 {mac} * enp4s0\n"
    ))
}

fn known(network: &Network, mac: &str) -> Option<Identity> {
    network
        .active_networks_with(&table(mac))
        .known()?
        .first()?
        .identity()
}

#[test]
fn absent_then_present_then_changed_then_gone() {
    let Some(bus) = TestBus::start() else { return };
    let mut setup = Setup::new(&bus);

    assert_eq!(
        setup
            .network
            .active_networks_with(&table("ac:84:c6:da:2b:20")),
        ActiveNetworks::Unknown
    );

    let mut daemon = Some(Daemon::start(&bus, &setup.poll, ethernet()));
    let changed = setup.run(&mut daemon, |network, _| {
        network.active_networks().known().is_some()
    });
    assert!(changed, "the snapshot arriving is a change");

    let router = Mac::parse("ac:84:c6:da:2b:20").unwrap();
    assert_eq!(
        known(&setup.network, "ac:84:c6:da:2b:20"),
        Some(Identity::Ethernet {
            uuid: UUID_WIRED.into(),
            gateway_mac: router
        })
    );

    let scan = daemon
        .as_mut()
        .unwrap()
        .fixture
        .objects
        .set(WIFI_DEVICE, crate::WIFI, "LastScan", Value::I64(2))
        .unwrap();
    daemon.as_mut().unwrap().peer.bus.send(scan).unwrap();
    let quiet = setup.run(&mut daemon, |_, _| true);
    assert!(!quiet, "a Wi-Fi scan does not change the identity");

    let gateway = daemon
        .as_mut()
        .unwrap()
        .fixture
        .objects
        .set(IP4_CONFIG, crate::IP4, "Gateway", string("192.168.0.254"))
        .unwrap();
    daemon.as_mut().unwrap().peer.bus.send(gateway).unwrap();
    assert!(
        setup.run(&mut daemon, |_, _| true),
        "a gateway change is announced"
    );
    let connections = setup
        .network
        .active_networks_with(&table("ac:84:c6:da:2b:20"));
    assert_eq!(
        connections.known().unwrap()[0]
            .gateway()
            .unwrap()
            .ip
            .to_string(),
        "192.168.0.254"
    );

    daemon = None;
    assert!(setup.run(&mut daemon, |network, _| {
        network.active_networks().known().is_none()
    }));
}
