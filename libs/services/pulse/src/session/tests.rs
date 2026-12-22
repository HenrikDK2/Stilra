use super::*;
use std::io::Write;
use stilra_pipewire::{
    frame::{begin_message, end_message},
    pod::{Builder, ids::param},
    protocol::opcode,
};
use stilra_test::wait_readable;

/// The daemon's end of a session.
struct Daemon {
    session: Session,
    peer: UnixStream,
}

fn app(name: &str) -> Identity {
    Identity {
        name: Some(name.into()),
        ..Identity::default()
    }
}

fn level(volume: u32, muted: bool) -> Level {
    Level {
        volume: vec![volume; CHANNELS],
        muted,
    }
}

impl Daemon {
    fn new() -> Self {
        let (client, peer) = UnixStream::pair().unwrap();
        peer.set_nonblocking(true).unwrap();
        Self {
            session: Session::over(client).unwrap(),
            peer,
        }
    }

    fn send(&mut self, id: u32, opcode: u8, fields: impl FnOnce(&mut Builder<'_>)) {
        let mut out = vec![];
        let start = begin_message(&mut out, id, opcode, 0);
        let mut builder = Builder::new(&mut out);
        let body = builder.push_struct();
        fields(&mut builder);
        builder.pop(body);
        builder.finish().unwrap();
        end_message(&mut out, start, 0).unwrap();
        self.peer.write_all(&out).unwrap();
        wait_readable(self.session.fd());
    }

    /// The session manager restores `level` on stream `id`.
    fn restores(&mut self, id: u32, level: &Level) {
        let bytes = props::write(level).unwrap();
        self.send(id, opcode::client_node_event::SET_PARAM, |fields| {
            fields.id(param::PROPS);
            fields.int(0);
            fields.pod(props::pod(&bytes).unwrap());
        });
        self.session.dispatch().unwrap();
    }

    /// Streams by ID: what is asked of each.
    fn streams(&self) -> Vec<(u32, &'static str)> {
        let streams = self.session.streams.iter();
        streams
            .map(|stream| {
                let purpose = match stream.purpose {
                    Purpose::Read => "read",
                    Purpose::Write { .. } => "write",
                    Purpose::Check { .. } => "check",
                };
                (stream.id, purpose)
            })
            .collect()
    }
}

#[test]
fn a_reading_ends_with_its_answer() {
    let mut daemon = Daemon::new();
    assert!(daemon.session.read(&app("Firefox")).unwrap());
    daemon.restores(2, &level(19_660, true));
    let events = daemon.session.take_events();
    assert_eq!(
        events,
        [SessionEvent::Level {
            app: app("Firefox"),
            volume: vec![19_660; CHANNELS],
            muted: true
        }]
    );
    assert!(daemon.session.idle());
}

#[test]
fn a_write_counts_once_it_is_read_back() {
    let mut daemon = Daemon::new();
    for volume in [100, 9_000] {
        daemon
            .session
            .write(&app("Firefox"), &[volume], false)
            .unwrap();
    }
    assert_eq!(
        daemon.streams(),
        [(2, "write")],
        "one stream for several steps"
    );
    daemon.restores(2, &level(65_536, false));
    assert_eq!(daemon.streams(), [(2, "write"), (3, "check")]);
    // Read too early: the old level again.
    daemon.restores(3, &level(65_536, false));
    assert_eq!(daemon.streams(), [(2, "write"), (4, "check")]);

    // Another step takes the place of the reading under way.
    daemon
        .session
        .write(&app("Firefox"), &[8_000], false)
        .unwrap();
    assert_eq!(daemon.streams(), [(2, "write"), (5, "check")]);
    daemon.restores(5, &level(8_001, false));
    let stored = SessionEvent::Stored {
        app: app("Firefox"),
    };
    assert_eq!(daemon.session.take_events(), [stored]);
    assert!(daemon.session.idle());
}

#[test]
fn a_store_that_keeps_another_level_ends_the_attempt() {
    let mut daemon = Daemon::new();
    daemon
        .session
        .write(&app("Firefox"), &[100], false)
        .unwrap();
    daemon.restores(2, &level(1, false));
    let mut readings = 0;
    while !daemon.session.idle() {
        let (check, _) = daemon.streams()[1];
        daemon.restores(check, &level(1, false));
        readings += 1;
        assert!(readings < 20);
    }
    assert!(daemon.session.take_events().is_empty());
}

#[test]
fn closing_the_list_ends_what_nobody_answered() {
    let mut daemon = Daemon::new();
    daemon.session.read(&app("Spotify")).unwrap();
    daemon.session.write(&app("mpv"), &[100], false).unwrap();
    daemon
        .session
        .write(&app("Firefox"), &[9_000], false)
        .unwrap();
    daemon.restores(4, &level(1, false));
    daemon.session.finish(false).unwrap();
    assert_eq!(daemon.streams(), [(4, "write"), (5, "check")]);
    daemon.restores(5, &level(9_000, false));
    assert!(daemon.session.idle());
}

#[test]
fn an_app_without_a_name_is_not_asked_for() {
    let mut daemon = Daemon::new();
    let session = &mut daemon.session;
    assert!(!session.read(&Identity::default()).unwrap());
    assert!(!session.write(&Identity::default(), &[1], false).unwrap());
    assert!(session.idle());
}

#[test]
fn damaged_messages_end_the_connection_without_a_panic() {
    let bytes = props::write(&level(500, false)).unwrap();
    let mut valid = vec![];
    let start = begin_message(&mut valid, 2, opcode::client_node_event::SET_PARAM, 0);
    let mut builder = Builder::new(&mut valid);
    let body = builder.push_struct();
    builder.id(param::PROPS);
    builder.int(0);
    builder.pod(props::pod(&bytes).unwrap());
    builder.pop(body);
    builder.finish().unwrap();
    end_message(&mut valid, start, 0).unwrap();

    stilra_test::robustness("session messages", &[&valid], |bytes| {
        let mut daemon = Daemon::new();
        let session = &mut daemon.session;
        session.read(&app("Firefox")).unwrap();
        session.input = bytes.to_vec();
        let _ = session.messages();
    });
}

#[test]
fn strange_levels_stay_in_range() {
    for (linear, raw) in [
        (f32::NAN, 0),
        (-1.0, 0),
        (1.0, 65_536),
        (0.027, 19_661),
        (f32::INFINITY, 0),
        (f32::MAX, 655_360),
    ] {
        let mut bytes = vec![];
        let mut builder = Builder::new(&mut bytes);
        let object = builder.push_object(0x40002, 2);
        builder.prop(0x10008, 0);
        builder.array(&[linear]);
        builder.pop(object);
        builder.finish().unwrap();
        let object = props::pod(&bytes).unwrap().as_object().unwrap();
        assert_eq!(props::read(&object).unwrap().volume, [raw], "{linear}");
    }
}

#[test]
fn a_write_that_waits_survives_the_close_where_levels_are_restored() {
    let mut daemon = Daemon::new();
    daemon.session.read(&app("Spotify")).unwrap();
    daemon
        .session
        .write(&app("Firefox"), &[9_000], false)
        .unwrap();
    daemon.session.finish(true).unwrap();
    assert_eq!(daemon.streams(), [(3, "write")]);
}

#[test]
fn muting_keeps_a_level_nobody_knows() {
    let mut daemon = Daemon::new();
    daemon.session.write(&app("Firefox"), &[], true).unwrap();
    daemon.restores(2, &level(19_660, false));
    let known = SessionEvent::Level {
        app: app("Firefox"),
        volume: vec![19_660; CHANNELS],
        muted: true,
    };
    assert_eq!(daemon.session.take_events(), [known]);
    daemon.restores(3, &level(19_660, true));
    assert!(daemon.session.idle());
}

#[test]
fn a_crowd_of_apps_opens_a_bounded_number_of_streams() {
    let mut daemon = Daemon::new();
    let opened = (0..500)
        .filter(|_| daemon.session.read(&app("Firefox")).unwrap())
        .count();
    assert_eq!(opened, MAX_STREAMS);
    assert!(!daemon.session.write(&app("Firefox"), &[1], false).unwrap());
}
