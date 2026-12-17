//! What the notification cases share: a private session bus with a scripted peer, the
//! `stilra-notify` daemon on it, and `Notify`/history calls that wait on the case
//! clock instead of blocking.
//!
//! ```text
//! let mut desk = Desk::start();
//! desk.daemon(journey, env!("CARGO_BIN_EXE_stilra-notify"), "notifications {\n}\n");
//! let id = desk.notify(journey, Note::new("Title", "Body"));
//! desk.until(journey, "the toast to open", |_| journey.layer("notifications").is_some());
//! ```

use crate::Journey;
pub use stilra_dbus::{Kind, Message, Value};
use stilra_dbus::{
    Type,
    testing::{ScriptedPeer, TestBus},
};
use stilra_wm_control::Compositor;

pub const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
pub const HISTORY_NAME: &str = "org.stilra.Notifications";
const HISTORY_PATH: &str = "/org/stilra/Notifications";
const BUS: &str = "org.freedesktop.DBus";
pub const LOW: u8 = 0;
pub const NORMAL: u8 = 1;
pub const CRITICAL: u8 = 2;
/// `NotificationClosed` reasons.
pub const EXPIRED: u32 = 1;
pub const DISMISSED: u32 = 2;
pub const CLOSED_BY_CALL: u32 = 3;

/// One `Notify` call.
pub struct Note {
    pub summary: String,
    pub body: String,
    pub replaces: u32,
    pub timeout: i32,
    pub actions: Vec<(String, String)>,
    pub hints: Vec<(String, Value)>,
}

impl Note {
    pub fn new(summary: &str, body: &str) -> Self {
        Self {
            summary: summary.into(),
            body: body.into(),
            replaces: 0,
            timeout: 0,
            actions: Vec::new(),
            hints: Vec::new(),
        }
    }

    pub fn timeout(mut self, ms: i32) -> Self {
        self.timeout = ms;
        self
    }

    pub fn replaces(mut self, id: u32) -> Self {
        self.replaces = id;
        self
    }

    pub fn action(mut self, key: &str, label: &str) -> Self {
        self.actions.push((key.into(), label.into()));
        self
    }

    pub fn urgency(mut self, level: u8) -> Self {
        self.hints.push(("urgency".into(), Value::Byte(level)));
        self
    }

    pub fn hint(mut self, key: &str, value: Value) -> Self {
        self.hints.push((key.into(), value));
        self
    }
}

/// One history row of `org.stilra.Notifications.Snapshot`.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub id: u32,
    pub summary: String,
    pub body: String,
    /// Still shown as a popup (the Python case's third column).
    pub open: bool,
}

/// A private session bus, one scripted peer on it, and the messages it received.
pub struct Desk {
    // Field order: the connection closes before the daemon dies.
    peer: ScriptedPeer,
    inbox: Vec<Message>,
    bus: TestBus,
}

impl Desk {
    /// Starts the bus. Panics when `dbus-daemon` is missing: a case must not pass without it.
    pub fn start() -> Self {
        let bus = TestBus::start().expect("the notification cases need dbus-daemon");
        let peer = bus.peer();

        Self {
            peer,
            inbox: Vec::new(),
            bus,
        }
    }

    pub fn address(&self) -> &str {
        self.bus.address()
    }

    /// Environment that points a child at this bus.
    pub fn env(&self) -> [(&'static str, String); 1] {
        [("DBUS_SESSION_BUS_ADDRESS", self.address().to_owned())]
    }

    /// Starts `stilra-notify` on the bus with `config` and waits until it serves the
    /// public name. Returns the app index.
    pub fn daemon<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        exe: &str,
        config: &str,
    ) -> usize {
        let path = journey.root().join("notify.conf");
        std::fs::write(&path, config).expect("write the notification config");
        let address = self.address().to_owned();
        let app = journey.launch_env(
            exe,
            &["--config", path.to_str().expect("utf-8 path")],
            &[("DBUS_SESSION_BUS_ADDRESS", &address)],
        );
        let mut asked = None;
        self.until(journey, "stilra-notify to serve the history name", |desk| {
            let Some(serial) = asked else {
                asked = Some(desk.send(Message::call(
                    BUS,
                    "/org/freedesktop/DBus",
                    BUS,
                    "NameHasOwner",
                    vec![Value::String(HISTORY_NAME.into())],
                )));
                return false;
            };

            let Some(reply) = desk.take(|message| message.reply_serial == Some(serial)) else {
                return false;
            };

            asked = None;
            reply.body == [Value::Bool(true)]
        });

        app
    }

    fn send(&mut self, message: Message) -> u32 {
        self.peer
            .bus
            .send(message)
            .expect("send on the private bus")
    }

    fn pump(&mut self) {
        if self.peer.bus.wants_write() {
            self.peer.bus.flush().expect("flush the private bus");
        }

        let read = self.peer.bus.poll_read().expect("read the private bus");
        self.inbox.extend(read);
    }

    /// Serves the case until `ready` holds on this desk (inbox pumped before each check).
    pub fn until<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        mut ready: impl FnMut(&mut Self) -> bool,
    ) {
        journey.until(what, |_| {
            self.pump();
            ready(self)
        });
    }

    fn take(&mut self, matches: impl Fn(&Message) -> bool) -> Option<Message> {
        self.pump();
        let at = self.inbox.iter().position(matches)?;

        Some(self.inbox.remove(at))
    }

    /// Calls `member` and serves the case until the reply arrives.
    pub fn call<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        (destination, path, interface): (&str, &str, &str),
        member: &str,
        body: Vec<Value>,
    ) -> Message {
        let serial = self.send(Message::call(destination, path, interface, member, body));
        let mut reply = None;
        self.until(journey, &format!("the {member} reply"), |desk| {
            reply = desk.take(|message| message.reply_serial == Some(serial));
            reply.is_some()
        });

        reply.expect("the reply")
    }

    /// `Notify`; returns the notification id.
    pub fn notify<C: Compositor>(&mut self, journey: &mut Journey<C>, note: Note) -> u32 {
        let strings = |items: Vec<String>| {
            Value::Array(
                Type::Basic('s'),
                items.into_iter().map(Value::String).collect(),
            )
        };

        let actions = note
            .actions
            .into_iter()
            .flat_map(|(key, label)| [key, label])
            .collect();
        let reply = self.call(
            journey,
            (NAME, PATH, NAME),
            "Notify",
            vec![
                Value::String("Journey".into()),
                Value::U32(note.replaces),
                Value::String(String::new()),
                Value::String(note.summary),
                Value::String(note.body),
                strings(actions),
                Value::dict_sv(note.hints),
                Value::I32(note.timeout),
            ],
        );
        assert_eq!(reply.kind, Kind::Return, "Notify failed: {:?}", reply.body);
        let [Value::U32(id)] = reply.body[..] else {
            panic!("Notify answered {:?}", reply.body)
        };

        id
    }

    /// A method of `org.stilra.Notifications` (`SetDnd`, `Dismiss`, ...).
    pub fn history<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        member: &str,
        body: Vec<Value>,
    ) -> Message {
        self.call(
            journey,
            (HISTORY_NAME, HISTORY_PATH, HISTORY_NAME),
            member,
            body,
        )
    }

    /// `CloseNotification` on the public interface.
    pub fn close<C: Compositor>(&mut self, journey: &mut Journey<C>, id: u32) {
        self.call(
            journey,
            (NAME, PATH, NAME),
            "CloseNotification",
            vec![Value::U32(id)],
        );
    }

    /// Do-not-disturb flag and rows, in history order.
    pub fn snapshot<C: Compositor>(&mut self, journey: &mut Journey<C>) -> (bool, Vec<Row>) {
        let reply = self.history(journey, "Snapshot", vec![]);
        let [Value::Bool(dnd), Value::Array(_, rows)] = &reply.body[..] else {
            panic!("Snapshot answered {:?}", reply.body)
        };

        let rows = rows
            .iter()
            .map(|row| {
                let Value::Struct(fields) = row else {
                    panic!("history row {row:?}")
                };

                let (
                    Value::U32(id),
                    Value::String(summary),
                    Value::String(body),
                    Value::Bool(open),
                ) = (&fields[0], &fields[2], &fields[3], &fields[4])
                else {
                    panic!("history row {fields:?}")
                };

                Row {
                    id: *id,
                    summary: summary.clone(),
                    body: body.clone(),
                    open: *open,
                }
            })
            .collect();

        (*dnd, rows)
    }

    /// Serves until signal `member` for notification `id` arrives; returns its body.
    pub fn signal<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        member: &str,
        id: u32,
    ) -> Vec<Value> {
        let mut found = None;
        self.until(journey, &format!("{member} for {id}"), |desk| {
            found = desk.take(|message| {
                message.kind == Kind::Signal
                    && message.member.as_deref() == Some(member)
                    && message.body.first() == Some(&Value::U32(id))
            });
            found.is_some()
        });

        found.expect("the signal").body
    }

    /// Subscribes to `org.stilra.Notifications` broadcasts (`Changed`).
    pub fn watch_history(&mut self) {
        let rule = format!("type='signal',interface='{HISTORY_NAME}'");
        self.peer.bus.add_match(&rule).expect("add a match rule");
    }

    /// Serves until a broadcast signal `member` (any body) arrives.
    pub fn broadcast<C: Compositor>(&mut self, journey: &mut Journey<C>, member: &str) {
        self.until(journey, &format!("the {member} broadcast"), |desk| {
            desk.take(|message| {
                message.kind == Kind::Signal && message.member.as_deref() == Some(member)
            })
            .is_some()
        });
    }

    /// Edits the daemon's config file in place (the daemon watches it and reloads).
    pub fn edit_config<C: Compositor>(
        &mut self,
        journey: &Journey<C>,
        edit: impl FnOnce(String) -> String,
    ) {
        let path = journey.root().join("notify.conf");
        let text = std::fs::read_to_string(&path).expect("read the config");
        std::fs::write(&path, edit(text)).expect("write the config");
    }

    /// Whether signal `member` for `id` has already arrived (never waits).
    pub fn has_signal(&mut self, member: &str, id: u32) -> bool {
        self.pump();

        self.inbox.iter().any(|message| {
            message.member.as_deref() == Some(member)
                && message.body.first() == Some(&Value::U32(id))
        })
    }
}
