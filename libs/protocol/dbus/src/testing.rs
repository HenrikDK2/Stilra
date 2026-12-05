//! Private bus and scripted peers for tests (feature `test-support`).
//!
//! ```
//! use stilra_dbus::testing::TestBus;
//!
//! // `start` returns `None` where dbus-daemon is not installed.
//! if let Some(bus) = TestBus::start() {
//!     let mut peer = bus.peer();
//!     let serial = peer.bus.request_name("org.example.Doc", 0).unwrap();
//!     assert!(peer.reply(serial).body.len() == 1);
//! }
//! ```

mod fixture_objects;
pub use fixture_objects::{FixtureObjects, dictionary};

use crate::{Connection, Kind, Message, Value};
use std::io::ErrorKind;
use std::os::fd::AsFd;
use std::process::Command;
use stilra_test::{KillOnDrop, Ready, Sandbox, wait_ready};

/// A private `dbus-daemon` that dies, with its socket directory, on drop.
///
/// Uses the config named by `DBUS_TEST_SESSION_CONFIG` when set, else
/// `--session`. The socket lives in a per-bus [`Sandbox`], unique by process id
/// and counter, so parallel tests never share a bus.
pub struct TestBus {
    // Field order: the daemon dies before its directory is removed.
    _daemon: KillOnDrop,
    sandbox: Sandbox,
    address: String,
}

impl TestBus {
    /// Starts a daemon and waits for it to print its address.
    ///
    /// Returns `None`, after printing a SKIP note, when `dbus-daemon` is not
    /// installed.
    pub fn start() -> Option<Self> {
        let sandbox = Sandbox::new("stilra-dbus-bus");
        let address = format!("unix:path={}", sandbox.join("bus").display());
        let configuration = std::env::var("DBUS_TEST_SESSION_CONFIG")
            .map(|path| format!("--config-file={path}"))
            .unwrap_or_else(|_| "--session".into());
        let mut command = Command::new("dbus-daemon");
        command.args([
            configuration.as_str(),
            "--nofork",
            "--print-address=1",
            &format!("--address={address}"),
        ]);

        let (daemon, ready) = match KillOnDrop::spawn_ready(&mut command) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                eprintln!("SKIP private bus flow: dbus-daemon absent");
                return None;
            }
            result => result.unwrap(),
        };

        assert!(ready.starts_with(&address), "dbus-daemon said {ready:?}");

        Some(Self {
            _daemon: daemon,
            sandbox,
            address,
        })
    }

    /// Bus address for [`Connection::connect`].
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Directory owned by this bus, removed with it. Put test files here.
    pub fn sandbox(&self) -> &Sandbox {
        &self.sandbox
    }

    /// Connects a new scripted peer.
    pub fn peer(&self) -> ScriptedPeer {
        ScriptedPeer::connect(&self.address)
    }
}

/// A bus connection driven by the test, one message at a time.
///
/// `receive` blocks on socket readiness, with no sleeping or polling, and
/// keeps messages that did not match for later calls.
pub struct ScriptedPeer {
    /// The underlying connection, for sending and for handing to the code
    /// under test.
    pub bus: Connection,
    pending: Vec<Message>,
}

impl ScriptedPeer {
    /// Wait for a GetManagedObjects call at this fixture's root and send its current tree.
    pub fn reply_to_snapshot(&mut self, objects: &FixtureObjects) -> std::io::Result<u32> {
        let call = self.receive(|message| {
            message.kind == Kind::Call
                && message.path.as_deref() == Some(objects.root())
                && message.interface.as_deref() == Some("org.freedesktop.DBus.ObjectManager")
                && message.member.as_deref() == Some("GetManagedObjects")
        });

        self.bus.send(call.reply(vec![objects.snapshot()]))
    }

    /// Connects to `address` and completes the `Hello` handshake.
    pub fn connect(address: &str) -> Self {
        let mut peer = Self {
            bus: Connection::connect(address).unwrap(),
            pending: Vec::new(),
        };

        // The Hello call always has serial 1. Its reply carries the unique name.
        let hello = peer.reply(1);

        match hello.body.as_slice() {
            [Value::String(name)] => assert!(name.starts_with(':')),
            body => panic!("unexpected Hello reply {body:?}"),
        }

        peer
    }

    /// Blocks until a message accepted by `matches` arrives and returns it.
    pub fn receive(&mut self, matches: impl Fn(&Message) -> bool) -> Message {
        loop {
            if let Some(index) = self.pending.iter().position(&matches) {
                return self.pending.remove(index);
            }

            match wait_ready(self.bus.as_fd(), self.bus.wants_write()) {
                Ready::Writable => self.bus.flush().unwrap(),
                Ready::Readable => self.pending.extend(self.bus.poll_read().unwrap()),
            }
        }
    }

    /// Blocks for the method return answering `serial`. Panics on an error reply.
    pub fn reply(&mut self, serial: u32) -> Message {
        let message = self.receive(|message| message.reply_serial == Some(serial));
        assert_eq!(message.kind, Kind::Return, "{:?}", message.body);

        message
    }
}
