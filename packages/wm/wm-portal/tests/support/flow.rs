//! One flow: sandbox, D-Bus peers, portal processes, an optional fake wm
//! and an optional fake PipeWire daemon, all watched by one epoll set.
//! Every wait blocks on readiness; the timer only fails a hung flow.
use super::{
    FRONTEND_NAME, PORTAL_NAME, Sandbox, pipewire::FakePipewire, portal::Portal, string, wm::FakeWm,
};

use std::os::fd::AsFd;
use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::event::{Poll, Timer};

const TIMEOUT_TOKEN: u64 = 1;
pub(super) const WM_TOKEN: u64 = 2;
/// Fake PipeWire daemon tokens: `PIPEWIRE_TOKEN..PIPEWIRE_TOKEN_END`.
pub(super) const PIPEWIRE_TOKEN: u64 = 10;
pub(super) const PIPEWIRE_TOKEN_END: u64 = PEER_TOKEN;
const PEER_TOKEN: u64 = 100;
pub(super) const CHILD_TOKEN: u64 = 1000;

/// Hung-flow guard; healthy flows finish far below it.
const TIMEOUT_NS: u64 = 5_000_000_000;

const NAME_FLAG_DO_NOT_QUEUE: u32 = 4;
const NAME_PRIMARY_OWNER: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub struct PeerId(usize);

/// A fake bus client: frontend, app, systemd or PermissionStore.
struct Peer {
    bus: Connection,
    /// Received messages no wait has consumed yet.
    inbox: Vec<Message>,
}

/// Field order is drop order: processes die before the bus they use.
pub struct Flow {
    pub(super) children: Vec<Portal>,
    pub wm: Option<FakeWm>,
    pub pipewire: Option<FakePipewire>,
    /// `None` once disconnected.
    peers: Vec<Option<Peer>>,
    pub(super) poll: Poll,
    _timeout: Timer,
    pub sandbox: Sandbox,
}

impl Flow {
    pub fn new() -> Self {
        let sandbox = Sandbox::start();
        let poll = Poll::new().unwrap();
        let timeout = Timer::new().unwrap();

        timeout.set(TIMEOUT_NS).unwrap();
        poll.watch(timeout.as_fd(), TIMEOUT_TOKEN).unwrap();

        Self {
            children: Vec::new(),
            wm: None,
            pipewire: None,
            peers: Vec::new(),
            poll,
            _timeout: timeout,
            sandbox,
        }
    }

    /// Runs the event loop until `done` holds.
    pub fn until(&mut self, done: impl Fn(&Self) -> bool) {
        while !done(self) {
            self.step();
        }
    }

    fn step(&mut self) {
        for (index, peer) in self.peers.iter().enumerate() {
            if let Some(peer) = peer {
                let token = PEER_TOKEN + index as u64;
                let writing = peer.bus.wants_write();

                self.poll
                    .interest(peer.bus.as_fd(), token, true, writing)
                    .unwrap();
            }
        }

        match self.poll.wait().unwrap() {
            TIMEOUT_TOKEN => self.timed_out(),
            WM_TOKEN => self.wm.as_mut().expect("wm watched").dispatch(),
            token if token >= CHILD_TOKEN => self.child_output((token - CHILD_TOKEN) as usize),
            token if (PIPEWIRE_TOKEN..PIPEWIRE_TOKEN_END).contains(&token) => {
                self.pipewire_ready(token - PIPEWIRE_TOKEN);
            }
            token => self.peer_ready((token - PEER_TOKEN) as usize),
        }
    }

    fn peer_ready(&mut self, index: usize) {
        let peer = self.peers[index].as_mut().expect("live peer");

        peer.bus.flush().unwrap();

        let messages = peer.bus.poll_read().unwrap();

        peer.inbox.extend(messages);
    }

    fn timed_out(&self) -> ! {
        let logs: Vec<String> = self.children.iter().map(Portal::log).collect();

        panic!("flow timed out; child stderr: {logs:#?}");
    }

    /// Connects a new bus client and waits for its unique name.
    pub fn peer(&mut self) -> PeerId {
        let bus = Connection::connect(&self.sandbox.address).unwrap();
        let index = self.peers.len();

        self.poll
            .watch(bus.as_fd(), PEER_TOKEN + index as u64)
            .unwrap();
        self.peers.push(Some(Peer {
            bus,
            inbox: Vec::new(),
        }));

        let id = PeerId(index);

        // Hello is always serial 1.
        let hello = self.receive(id, |message| message.reply_serial == Some(1));

        assert!(
            matches!(hello.body.as_slice(), [Value::String(name)] if name.starts_with(':')),
            "Hello reply {hello:?}"
        );

        id
    }

    fn live(&mut self, id: PeerId) -> &mut Peer {
        self.peers[id.0].as_mut().expect("peer is connected")
    }

    /// Closes the peer's connection; the bus drops its names.
    pub fn disconnect(&mut self, id: PeerId) {
        self.peers[id.0] = None;
    }

    pub fn send(&mut self, id: PeerId, message: Message) -> u32 {
        self.live(id).bus.send(message).unwrap()
    }

    /// Waits for the first unconsumed message `matches` accepts.
    pub fn receive(&mut self, id: PeerId, matches: impl Fn(&Message) -> bool) -> Message {
        loop {
            let peer = self.live(id);

            if let Some(index) = peer.inbox.iter().position(&matches) {
                return peer.inbox.remove(index);
            }

            self.step();
        }
    }

    /// True when some unconsumed message matches; never waits.
    pub fn has_received(&mut self, id: PeerId, matches: impl Fn(&Message) -> bool) -> bool {
        self.live(id).inbox.iter().any(matches)
    }

    /// Waits for the reply (return or error) to an earlier call.
    pub fn reply_to(&mut self, id: PeerId, serial: u32) -> Message {
        self.receive(id, |message| message.reply_serial == Some(serial))
    }

    pub fn call(&mut self, id: PeerId, message: Message) -> Message {
        let serial = self.send(id, message);

        self.reply_to(id, serial)
    }

    /// Waits for a method call to the peer with this member.
    pub fn incoming(&mut self, id: PeerId, member: &str) -> Message {
        self.receive(id, |message| {
            message.kind == Kind::Call && message.member.as_deref() == Some(member)
        })
    }

    pub fn answer(&mut self, id: PeerId, call: &Message, body: Vec<Value>) {
        self.send(id, call.reply(body));
    }

    pub fn own(&mut self, id: PeerId, name: &str) {
        let request = Message::bus(
            "RequestName",
            vec![string(name), Value::U32(NAME_FLAG_DO_NOT_QUEUE)],
        );
        let reply = self.call(id, request);

        assert_eq!(reply.body, [Value::U32(NAME_PRIMARY_OWNER)], "own {name}");
    }

    /// Subscribes to NameOwnerChanged for `name`.
    pub fn watch_owner(&mut self, id: PeerId, name: &str) {
        let sender = "sender='org.freedesktop.DBus'";
        let rule = format!("type='signal',{sender},member='NameOwnerChanged',arg0='{name}'");
        let reply = self.call(id, Message::bus("AddMatch", vec![string(&rule)]));

        assert_eq!(reply.kind, Kind::Return);
    }

    /// Waits for the next owner change of `name`; returns the new owner
    /// (empty when the name lost its owner).
    pub fn owner_change(&mut self, id: PeerId, name: &str) -> String {
        let signal = self.receive(id, |message| {
            message.member.as_deref() == Some("NameOwnerChanged")
                && message.body.first() == Some(&string(name))
        });

        match signal.body.as_slice() {
            [_, _, Value::String(owner)] => owner.clone(),
            body => panic!("NameOwnerChanged body {body:?}"),
        }
    }

    pub fn has_owner(&mut self, id: PeerId, name: &str) -> bool {
        let reply = self.call(id, Message::bus("NameHasOwner", vec![string(name)]));

        reply.body == [Value::Bool(true)]
    }

    /// The portal frontend: watches the portal name, then owns its own name,
    /// both before any portal starts.
    pub fn frontend(&mut self) -> PeerId {
        let frontend = self.peer();

        self.watch_owner(frontend, PORTAL_NAME);
        self.own(frontend, FRONTEND_NAME);

        frontend
    }
}
