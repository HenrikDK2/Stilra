use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, BufRead, BufReader, Write},
    os::fd::AsFd,
    path::Path,
    process::{Child, Command, Stdio},
};

use stilra_dbus::{Connection, Kind, Message, NameWatch, Type, Value};
use stilra_notifications::{NAME, Notification, Server};

const OBJECT: &str = "/org/freedesktop/Notifications";
const PRIVATE_BUS: &[u8] = br#"<busconfig>
  <type>session</type><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/>
  </policy>
</busconfig>"#;

/// Real mako connection on a bus whose address is only handed to our child.
pub struct Backend {
    _daemon: Process,
    _mako: Process,
    pub bus: Connection,
    watch: NameWatch,
    queued: BTreeSet<u32>,
    pending: BTreeMap<u32, u32>,
    active: BTreeMap<u32, u32>,
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Backend {
    pub fn start(binary: &Path) -> io::Result<Self> {
        let mut config = stilra_sys::memory::anonymous_file()?;
        config.write_all(PRIVATE_BUS)?;
        stilra_sys::memory::seal(&config)?;
        let mut daemon = Command::new("dbus-daemon");
        let fd = stilra_sys::inherit::descriptor(&mut daemon, config)?;
        daemon
            .arg(format!("--config-file=/proc/self/fd/{fd}"))
            .args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped());
        let mut daemon = Process(stilra_sys::inherit::spawn_bound(daemon)?);
        let mut address = String::new();
        BufReader::new(daemon.0.stdout.take().unwrap()).read_line(&mut address)?;
        let address = address.trim();

        if address.is_empty() {
            return Err(io::Error::other(
                "private notification bus did not report an address",
            ));
        }

        let mut bus = Connection::connect(address)?;
        let watch = NameWatch::name(&mut bus, NAME)?;
        bus.add_match(concat!(
            "type='signal',interface='org.freedesktop.Notifications',",
            "path='/org/freedesktop/Notifications'",
        ))?;
        let mut mako = Command::new(binary);
        mako.env("DBUS_SESSION_BUS_ADDRESS", address).args([
            "--history",
            "0",
            "--ignore-timeout",
            "0",
            "--markup",
            "1",
        ]);
        let mako = Process(stilra_sys::inherit::spawn_bound(mako)?);

        Ok(Self {
            _daemon: daemon,
            _mako: mako,
            bus,
            watch,
            queued: BTreeSet::new(),
            pending: BTreeMap::new(),
            active: BTreeMap::new(),
        })
    }

    pub fn submit(&mut self, id: u32) {
        self.queued.insert(id);
    }

    pub fn ready(&mut self, server: &mut Server, public: &mut Connection) -> io::Result<()> {
        self.bus.flush()?;

        for message in self.bus.poll_read()? {
            if let Some(change) = self.watch.handle(&mut self.bus, &message)? {
                if change.previous.is_some() {
                    self.active.clear();
                    self.pending.clear();
                }

                continue;
            }

            if self.watch.owner(NAME).is_none()
                || message.sender.as_deref() != self.watch.owner(NAME)
            {
                continue;
            }

            if matches!(message.kind, Kind::Return | Kind::Error)
                && let Some(id) = message
                    .reply_serial
                    .and_then(|serial| self.pending.remove(&serial))
            {
                if let [Value::U32(remote)] = message.body.as_slice() {
                    self.active.insert(id, *remote);
                }
            } else if message.kind == Kind::Signal && message.interface.as_deref() == Some(NAME) {
                self.signal(server, public, &message)?;
            }
        }

        self.sync(server)
    }

    fn signal(
        &mut self,
        server: &mut Server,
        public: &mut Connection,
        message: &Message,
    ) -> io::Result<()> {
        let [Value::U32(remote), value] = message.body.as_slice() else {
            return Ok(());
        };

        let Some(id) = self
            .active
            .iter()
            .find_map(|(&id, &current)| (current == *remote).then_some(id))
        else {
            return Ok(());
        };

        match (message.member.as_deref(), value) {
            (Some("NotificationClosed"), Value::U32(reason)) => {
                self.active.remove(&id);
                server.backend_close(public, id, *reason)?;
            }
            (Some("ActionInvoked"), Value::String(action)) => {
                server.action(public, id, action, None)?
            }
            (Some("ActivationToken"), Value::String(token)) => {
                server.activation_token(public, id, token)?
            }
            _ => {}
        }

        Ok(())
    }

    pub fn sync(&mut self, server: &Server) -> io::Result<()> {
        let visible = |id| server.history().active_popups().any(|item| item.id == id);
        self.queued.retain(|id| visible(*id));
        let Some(owner) = self.watch.owner(NAME) else {
            return Ok(());
        };

        let closed: Vec<_> = self
            .active
            .iter()
            .filter(|(id, _)| !visible(**id))
            .map(|(&id, &remote)| (id, remote))
            .collect();
        for (id, remote) in closed {
            self.active.remove(&id);
            let mut message = Message::call(
                owner,
                OBJECT,
                NAME,
                "CloseNotification",
                vec![Value::U32(remote)],
            );
            message.flags = 1;
            self.bus.send(message)?;
        }

        let ready: Vec<_> = self
            .queued
            .iter()
            .copied()
            .filter(|id| !self.pending.values().any(|pending| pending == id))
            .collect();
        for id in ready {
            self.queued.remove(&id);
            let Some(item) = server.history().toasts().find(|item| item.id == id) else {
                continue;
            };

            let body = body(item, self.active.get(&id).copied().unwrap_or_default());
            let serial = self
                .bus
                .send(Message::call(owner, OBJECT, NAME, "Notify", body))?;
            self.pending.insert(serial, id);
        }

        Ok(())
    }
}

impl AsFd for Backend {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.bus.as_fd()
    }
}

fn body(item: &Notification, replaces: u32) -> Vec<Value> {
    let actions = item
        .actions
        .iter()
        .flat_map(|action| [action.key.clone(), action.label.clone()])
        .map(Value::String)
        .collect();
    let mut hints = vec![
        ("urgency".into(), Value::Byte(item.urgency)),
        ("suppress-sound".into(), Value::Bool(true)),
    ];

    if let Some(value) = item.progress {
        hints.push(("value".into(), Value::I32(i32::from(value))));
    }

    if let Some(image) = &item.image {
        hints.push(("image-data".into(), image.wire()));
    }

    vec![
        Value::String(item.app.clone()),
        Value::U32(replaces),
        Value::String(String::new()),
        Value::String(item.summary.clone()),
        Value::String(item.markup()),
        Value::Array(Type::Basic('s'), actions),
        Value::dict_sv(hints),
        Value::I32(0),
    ]
}
