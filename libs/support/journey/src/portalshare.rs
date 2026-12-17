//! What the portal and sharing cases share: a private session bus, a Stilra portal
//! backend on it (`wm-portal` on wm's private portal connection, or
//! `files --file-chooser-portal`), and the test standing in for the third-party
//! frontend (`xdg-desktop-portal`): it owns `org.freedesktop.portal.Desktop`, so the
//! backend accepts its `org.freedesktop.impl.portal.*` calls.
//!
//! ```text
//! let mut desk = Desk::start(journey);
//! desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"));
//! let serial = desk.send(Desk::impl_call(SCREENSHOT, "PickColor", body));
//! desk.until(journey, "the pick overlay", |journey, _| journey.layer("wm-share").is_some());
//! let reply = desk.reply(journey, serial);
//! ```
//!
//! Waits serve the compositor and read the bus together: the clock stays frozen
//! while the compositor or the bus has input, and advances one frame after at most
//! one frame of real time when both are idle, as [`Journey::until`] does for apps.

use crate::{Compositor, Input, Journey};
use std::{
    fs::File,
    os::fd::AsFd,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};

use stilra_dbus::{Connection, testing::TestBus};
pub use stilra_dbus::{Kind, Message, Type, Value};
use stilra_sys::event::{Poll, wait_readable};

pub const FRONTEND: &str = "org.freedesktop.portal.Desktop";
pub const WM_PORTAL: &str = "org.freedesktop.impl.portal.desktop.wm";
pub const FILES_PORTAL: &str = "org.freedesktop.impl.portal.desktop.files";
pub const OBJECT: &str = "/org/freedesktop/portal/desktop";
const DBUS: &str = "org.freedesktop.DBus";
/// One output refresh at the harness default of 120 Hz.
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 120);

/// A backend process on the private bus; killed when dropped.
struct Backend {
    name: String,
    child: Child,
    log: PathBuf,
}

impl Backend {
    fn report(&mut self) -> String {
        let status = match self.child.try_wait() {
            Ok(Some(status)) => status.to_string(),
            _ => "running".into(),
        };

        let log = std::fs::read_to_string(&self.log).unwrap_or_default();
        let start = (log.len().saturating_sub(3000)..log.len())
            .find(|&at| log.is_char_boundary(at))
            .unwrap_or(log.len());

        format!("{} ({status}):\n{}", self.name, &log[start..])
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The private bus, its backends and the frontend's connection.
pub struct Desk {
    backends: Vec<Backend>,
    bus: Connection,
    inbox: Vec<Message>,
    root: PathBuf,
    // Last: the daemon outlives the connections and backends above.
    daemon: TestBus,
}

impl Desk {
    /// Starts a private bus and takes the frontend name on it.
    pub fn start<C: Compositor>(journey: &Journey<C>) -> Self {
        let daemon = TestBus::start().expect("dbus-daemon in the dev shell");
        let bus = Connection::connect_with_fds(daemon.address()).expect("connect the bus");
        let mut desk = Self {
            backends: Vec::new(),
            bus,
            inbox: Vec::new(),
            root: journey.home().parent().expect("case root").to_owned(),
            daemon,
        };

        // Hello is serial 1 and must be answered before anything else is sent.
        desk.blocking_reply(1);
        let serial = desk.bus.request_name(FRONTEND, 4).expect("request name");
        let owned = desk.blocking_reply(serial);
        assert_eq!(owned.body, [Value::U32(1)], "frontend name not granted");

        desk
    }

    /// The case's private directory, where backends keep their sockets and logs.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub fn address(&self) -> &str {
        self.daemon.address()
    }

    /// Reads the bus until the reply to `serial` arrives, without serving the
    /// compositor: only for bus-daemon calls, which never wait on a client.
    fn blocking_reply(&mut self, serial: u32) -> Message {
        loop {
            if let Some(reply) = self.take(|m| m.reply_serial == Some(serial)) {
                return reply;
            }

            self.bus.flush().expect("flush the bus");
            wait_readable(self.bus.as_fd(), Duration::from_secs(5)).expect("wait for the bus");
            self.pump();
        }
    }

    /// Starts `wm-portal` on wm's private portal connection, as wm spawns it, and
    /// waits until it owns its bus name. `env` adds variables (`WM_TEST_*`).
    pub fn wm_portal<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        exe: &str,
        env: &[(&str, &str)],
    ) {
        let socket = journey.connect_portal();
        self.spawn(journey, exe, &[], env, Some(socket));
        self.until_owner(journey, WM_PORTAL);
    }

    /// Starts a backend process on the bus. With `socket`, it gets that compositor
    /// connection as `WAYLAND_SOCKET`; otherwise it gets an ordinary client socket.
    pub fn spawn<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        exe: &str,
        args: &[&str],
        env: &[(&str, &str)],
        socket: Option<std::os::unix::net::UnixStream>,
    ) {
        let name = exe.rsplit('/').next().unwrap_or(exe).to_owned();
        let socket = socket.unwrap_or_else(|| journey.connect_external());
        let mut command = Command::new(exe);
        command
            .args(args)
            .envs(env.iter().copied())
            .env("DBUS_SESSION_BUS_ADDRESS", self.daemon.address())
            .env("STILRA_SESSION", "1")
            .current_dir(journey.home());
        let number =
            stilra_sys::inherit::descriptor(&mut command, &socket).expect("pass the socket");
        let index = self.backends.len();
        let log = self.root.join(format!("{name}-{index}.log"));
        let output = File::create(&log).expect("create the backend log");
        command
            .env("WAYLAND_SOCKET", number.to_string())
            .stdin(Stdio::null())
            .stdout(output.try_clone().expect("duplicate the log"))
            .stderr(output);
        let child = stilra_sys::inherit::spawn_bound(command)
            .unwrap_or_else(|error| panic!("start {exe}: {error}"));
        self.backends.push(Backend { name, child, log });
    }

    /// Waits until `name` has an owner on the bus.
    pub fn until_owner<C: Compositor>(&mut self, journey: &mut Journey<C>, name: &str) {
        let mut asked: Option<u32> = None;
        self.until(journey, &format!("{name} on the bus"), |_, desk| {
            if let Some(serial) = asked
                && let Some(reply) = desk.take(|m| m.reply_serial == Some(serial))
            {
                asked = None;

                if reply.body == [Value::Bool(true)] {
                    return true;
                }
            }

            if asked.is_none() {
                let call = Message::call(
                    DBUS,
                    "/org/freedesktop/DBus",
                    DBUS,
                    "NameHasOwner",
                    vec![Value::String(name.into())],
                );
                asked = Some(desk.send(call));
            }

            false
        });
    }

    /// A call to the `wm-portal` backend object.
    pub fn impl_call(interface: &str, member: &str, body: Vec<Value>) -> Message {
        Message::call(WM_PORTAL, OBJECT, interface, member, body)
    }

    /// Sends `message`; returns its serial without waiting.
    pub fn send(&mut self, message: Message) -> u32 {
        let serial = self.bus.send(message).expect("send on the bus");
        self.bus.flush().expect("flush the bus");

        serial
    }

    /// Subscribes to signals matching `rule` (a D-Bus match rule).
    pub fn add_match<C: Compositor>(&mut self, journey: &mut Journey<C>, rule: &str) {
        let serial = self.bus.add_match(rule).expect("add match");
        self.reply(journey, serial);
    }

    fn pump(&mut self) {
        self.bus.flush().expect("flush the bus");
        self.inbox
            .extend(self.bus.poll_read().expect("read the private bus"));
    }

    /// Removes and returns the first queued message `matches` accepts.
    pub fn take(&mut self, matches: impl Fn(&Message) -> bool) -> Option<Message> {
        let index = self.inbox.iter().position(matches)?;

        Some(self.inbox.remove(index))
    }

    /// Serves until the reply to `serial` arrives (method return or error).
    pub fn reply<C: Compositor>(&mut self, journey: &mut Journey<C>, serial: u32) -> Message {
        self.until_message(journey, &format!("the reply to call {serial}"), |m| {
            m.reply_serial == Some(serial)
        })
    }

    /// Serves until a message `matches` accepts arrives, and returns it.
    pub fn until_message<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        matches: impl Fn(&Message) -> bool,
    ) -> Message {
        let mut found = None;
        self.until(journey, what, |_, desk| {
            found = desk.take(&matches);
            found.is_some()
        });

        found.expect("the matching message")
    }

    /// Serves the compositor and the bus until `ready` holds (inbox read before each
    /// check). Fails after the wait limit of virtual time ([`crate::limits::wait`]) or
    /// when a backend exits.
    pub fn until<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        mut ready: impl FnMut(&mut Journey<C>, &mut Self) -> bool,
    ) {
        let poll = Poll::new().expect("epoll");
        poll.watch(journey.wakeups(), 1)
            .expect("watch the compositor");
        poll.watch(self.bus.as_fd(), 2).expect("watch the bus");
        let (mut waited, limit) = (Duration::ZERO, crate::limits::wait());
        journey.advance(Duration::ZERO);

        loop {
            self.pump();

            if ready(journey, self) {
                return;
            }

            if let Some(backend) = self
                .backends
                .iter_mut()
                .find_map(|b| matches!(b.child.try_wait(), Ok(Some(_))).then_some(b))
            {
                panic!("waiting for {what}: backend exited: {}", backend.report());
            }

            if waited > limit {
                let reports: Vec<_> = self.backends.iter_mut().map(Backend::report).collect();
                let shot = journey.shot("timeout");
                panic!(
                    "waiting for {what}: timed out after {limit:?}; last frame {}\n{}",
                    shot.display(),
                    reports.join("\n")
                );
            }

            let busy = wait_readable(poll.as_fd(), FRAME).expect("wait for wakeups");
            let step = if busy { Duration::ZERO } else { FRAME };
            waited += step;
            journey.advance(step);
        }
    }

    /// Serves until a presented frame satisfies `ready`, and returns it.
    pub fn until_frame<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        mut ready: impl FnMut(&crate::Frame) -> bool,
    ) -> crate::Frame {
        let mut found = None;
        self.until(journey, what, |journey, _| {
            let frame = journey.frame();
            let done = ready(&frame);
            found = done.then_some(frame);
            done
        });

        found.expect("the matching frame")
    }

    /// Runs `step`, then serves until `rect` differs from how it looked before by more
    /// than `tolerance` in some channel; returns the new frame.
    pub fn until_changed<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        rect: crate::Rect,
        tolerance: u8,
        step: impl FnOnce(&mut Journey<C>),
    ) -> crate::Frame {
        let before = journey.frame();
        step(journey);
        self.until_frame(journey, what, |frame| {
            crate::frame::max_difference(&before, frame, rect) > tolerance
        })
    }

    /// The backend log so far (`index` in start order).
    pub fn log(&self, index: usize) -> String {
        std::fs::read_to_string(&self.backends[index].log).unwrap_or_default()
    }

    /// Kills backend `index` (a crash, as the frontend sees it).
    pub fn kill(&mut self, index: usize) {
        let backend = &mut self.backends[index];
        let _ = backend.child.kill();
        let _ = backend.child.wait();
        self.backends.remove(index);
    }
}

/// Moves the pointer to output pixel `(x, y)`, then settles.
pub fn point<C: Compositor>(journey: &mut Journey<C>, x: i32, y: i32) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
    journey.advance(Duration::ZERO);
}

/// A left click at output pixel `(x, y)`.
pub fn click<C: Compositor>(journey: &mut Journey<C>, x: i32, y: i32) {
    point(journey, x, y);
    journey.input(Input::Button {
        code: crate::BUTTON_LEFT,
        down: true,
    });
    journey.advance(Duration::ZERO);
    journey.input(Input::Button {
        code: crate::BUTTON_LEFT,
        down: false,
    });
    journey.advance(Duration::ZERO);
}

/// `a{sv}` from pairs.
pub fn options(items: Vec<(&str, Value)>) -> Value {
    Value::dict_sv(items.into_iter().map(|(k, v)| (k.to_owned(), v)))
}

/// The `a{sv}` results of a `(ua{sv})` portal response, with the code.
pub fn response(message: &Message) -> (u32, std::collections::BTreeMap<String, Value>) {
    let [Value::U32(code), results] = message.body.as_slice() else {
        panic!("not a portal response: {message:?}");
    };

    let results = results
        .as_dict_sv()
        .map(|map| {
            map.into_iter()
                .map(|(k, v)| (k.to_owned(), v.clone()))
                .collect()
        })
        .unwrap_or_default();

    (*code, results)
}
