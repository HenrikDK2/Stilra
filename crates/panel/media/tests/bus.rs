use panel_media::{Change, Media, Transport};
use shared_dbus::{Connection, Kind, Message, Type, Value};
use std::io::{BufRead, BufReader};
use std::os::fd::{AsFd, AsRawFd};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use wm_sys::event::{Poll, Timer};

const NOTIFY: &str = "org.freedesktop.Notifications";
const NOTIFY_PATH: &str = "/org/freedesktop/Notifications";
const PLAYER: &str = "org.mpris.MediaPlayer2.flow";
const PLAYER_IF: &str = "org.mpris.MediaPlayer2.Player";
const PLAYER_PATH: &str = "/org/mpris/MediaPlayer2";

struct Daemon(Child, PathBuf);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn start() -> (Daemon, String) {
    let dir = std::env::temp_dir().join(format!("panel-media-bus-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let address = format!("unix:path={}", dir.join("bus").display());
    let config = std::env::var("DBUS_TEST_SESSION_CONFIG")
        .map(|p| format!("--config-file={p}"))
        .unwrap_or("--session".into());
    let child = Command::new("dbus-daemon")
        .args([
            &config,
            "--nofork",
            "--print-address=1",
            &format!("--address={address}"),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut daemon = Daemon(child, dir);
    let mut ready = String::new();
    BufReader::new(daemon.0.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert!(ready.starts_with(&address));

    (daemon, address)
}

struct Flow {
    media: Media,
    peer: Connection,
    poll: Poll,
    received: Vec<Message>,
    changes: Vec<Change>,
    _timeout: Timer,
}

impl Flow {
    fn new(address: &str) -> Self {
        let media = Media::connect(Some(address), None);
        let peer = Connection::connect(address).unwrap();
        let poll = Poll::new().unwrap();
        let timeout = Timer::new().unwrap();
        timeout.set(3_000_000_000).unwrap();
        poll.watch(timeout.as_fd(), 3).unwrap();
        poll.watch(peer.as_fd(), 1).unwrap();
        poll.watch(media.fds().next().unwrap().fd, 2).unwrap();

        Self {
            media,
            peer,
            poll,
            received: vec![],
            changes: vec![],
            _timeout: timeout,
        }
    }

    fn until(&mut self, ready: impl Fn(&Self) -> bool) {
        while !ready(self) {
            let interest = self.media.fds().next().unwrap();
            let fd = interest.fd.as_raw_fd();
            self.poll
                .interest(interest.fd, 2, true, interest.writable_interest)
                .unwrap();
            self.poll
                .interest(self.peer.as_fd(), 1, true, self.peer.wants_write())
                .unwrap();
            match self.poll.wait().unwrap() {
                1 => {
                    self.peer.flush().unwrap();
                    self.received.extend(self.peer.poll_read().unwrap())
                }
                2 => self.changes.extend(self.media.dispatch(fd)),
                _ => panic!("private bus flow timed out"),
            }
        }
    }

    fn message(&mut self, ready: impl Fn(&Message) -> bool) -> Message {
        self.until(|f| f.received.iter().any(&ready));
        self.received
            .remove(self.received.iter().position(ready).unwrap())
    }

    fn call(&mut self, member: &str, args: Vec<Value>) -> Vec<Value> {
        let serial = self
            .peer
            .send(Message::call(NOTIFY, NOTIFY_PATH, NOTIFY, member, args))
            .unwrap();
        let reply = self.message(|m| m.reply_serial == Some(serial));
        assert_eq!(reply.kind, Kind::Return);

        reply.body
    }

    fn notify(&mut self, replaces: u32, timeout: i32) -> u32 {
        let fields = vec![
            s("mail"),
            Value::U32(replaces),
            s("mail-icon"),
            s("subject"),
            s("body"),
            Value::Array(
                Type::Basic('s'),
                ["inline-reply", "Reply", "read", "Mark read"].map(s).into(),
            ),
            Value::dict_sv([("urgency".into(), Value::Byte(2))]),
            Value::I32(timeout),
        ];

        match self.call("Notify", fields).as_slice() {
            [Value::U32(id)] => *id,
            _ => panic!("missing id"),
        }
    }
}

fn s(value: &str) -> Value {
    Value::String(value.into())
}

#[test]
fn notification_and_player_session() {
    let (_daemon, address) = start();
    let mut flow = Flow::new(&address);
    flow.until(|f| f.media.notifications().available());
    assert_eq!(flow.call("GetServerInformation", vec![]).len(), 4);
    let capabilities = flow.call("GetCapabilities", vec![]);
    let [Value::Array(_, caps)] = capabilities.as_slice() else {
        panic!("missing capabilities");
    };

    assert!(caps.contains(&s("inline-reply")));
    let id = flow.notify(0, 0);
    assert!(flow.changes.contains(&Change::Popup(id)));
    flow.media.set_dnd(true);
    flow.changes.clear();
    let replaced = flow.notify(id, 500);
    assert_eq!(replaced, id);
    assert_eq!(flow.media.notifications().history().len(), 1);
    assert!(!flow.changes.contains(&Change::Popup(id)));
    let item = &flow.media.notifications().history()[0];
    assert_eq!(item.urgency, 2);
    flow.media.reply(id, "yes").unwrap();
    assert_eq!(
        flow.message(|m| m.member.as_deref() == Some("NotificationReplied"))
            .body,
        [Value::U32(id), s("yes")]
    );
    let expired = flow.notify(0, 20);
    flow.media
        .expire(flow.media.notifications().deadline().unwrap())
        .unwrap();
    flow.message(|m| {
        m.member.as_deref() == Some("NotificationClosed")
            && m.body == [Value::U32(expired), Value::U32(1)]
    });
    let id = flow.notify(0, 0);
    flow.media.invoke(id, "read").unwrap();
    flow.message(|m| {
        m.member.as_deref() == Some("ActionInvoked") && m.body == [Value::U32(id), s("read")]
    });
    let id = flow.notify(0, 0);
    flow.call("CloseNotification", vec![Value::U32(id)]);
    flow.message(|m| {
        m.member.as_deref() == Some("NotificationClosed")
            && m.body == [Value::U32(id), Value::U32(3)]
    });

    flow.peer.request_name(PLAYER, 4).unwrap();
    let query = flow.message(|m| m.kind == Kind::Call && m.member.as_deref() == Some("GetAll"));
    let metadata = Value::dict_sv([
        ("xesam:title".into(), s("song")),
        ("mpris:artUrl".into(), s("https://example.invalid/art")),
    ]);
    let properties = Value::dict_sv([
        ("Metadata".into(), metadata),
        ("Rate".into(), Value::Double(2.0)),
        ("PlaybackStatus".into(), s("Playing")),
        ("Position".into(), Value::I64(60)),
    ]);
    flow.peer.send(query.reply(vec![properties])).unwrap();
    flow.until(|f| f.media.players().active().is_some());
    let player = flow.media.players().active().unwrap();
    assert_eq!(player.title, "song");
    assert_eq!(player.art_url, None);
    flow.peer
        .send(Message::signal(
            PLAYER_PATH,
            PLAYER_IF,
            "Seeked",
            vec![Value::I64(10_000_000)],
        ))
        .unwrap();
    flow.until(|f| {
        f.media
            .players()
            .active()
            .unwrap()
            .position_us(Instant::now())
            >= 10_000_000
    });
    assert!(
        flow.media
            .players()
            .active()
            .unwrap()
            .position_us(Instant::now() + Duration::from_secs(2))
            >= 14_000_000
    );
    flow.media.transport(Transport::Next).unwrap();
    flow.message(|m| m.kind == Kind::Call && m.member.as_deref() == Some("Next"));
    flow.peer
        .send(Message::bus("ReleaseName", vec![s(PLAYER)]))
        .unwrap();
    flow.until(|f| f.media.players().active().is_none());
}
