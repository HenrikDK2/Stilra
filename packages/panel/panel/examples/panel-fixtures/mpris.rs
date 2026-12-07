//! MPRIS player fixture: transport commands change the shown track and state.
use crate::wire::*;
use crate::{Service, log};
use stilra_dbus::{Connection, Kind, Message, Type, Value};

const NAME: &str = "org.mpris.MediaPlayer2.PanelFixture";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const APPLICATION: &str = "org.mpris.MediaPlayer2";
const OBJECT: &str = "/org/mpris/MediaPlayer2";
const TRACKS: [(&str, &str); 4] = [
    (
        "Fixture Song: A recording of the orchestra rehearsing in an empty hall at dawn, \
         followed by a quiet interlude for piano, a bright fanfare for brass, and a final \
         movement played by the full ensemble",
        "Fixture Artist",
    ),
    ("", "Unnamed Artist"),
    (
        "Second Song: A recording of the orchestra rehearsing in an empty hall at dawn, \
         followed by a quiet interlude for piano, a bright fanfare for brass, and a final \
         movement played by the full ensemble",
        "Another Artist",
    ),
    ("Third Song", "Third Artist"),
];
const LENGTH_US: i64 = 215_000_000;
const POSITION_US: i64 = 64_000_000;

pub struct Player {
    playing: bool,
    track: usize,
}

impl Player {
    pub fn new() -> Self {
        Self {
            playing: true,
            track: 0,
        }
    }

    fn properties(&self) -> Vec<(&'static str, Value)> {
        let (title, artist) = TRACKS[self.track];
        let metadata = Value::dict_sv([
            ("xesam:title".into(), string(title)),
            (
                "xesam:artist".into(),
                Value::Array(Type::Basic('s'), vec![string(artist)]),
            ),
            ("mpris:length".into(), Value::I64(LENGTH_US)),
            (
                "mpris:trackid".into(),
                path(&format!("/track/{}", self.track)),
            ),
        ]);

        vec![
            ("Metadata", metadata),
            (
                "PlaybackStatus",
                string(if self.playing { "Playing" } else { "Paused" }),
            ),
            ("Position", Value::I64(POSITION_US)),
            ("Rate", Value::Double(1.0)),
        ]
    }

    fn command(&mut self, member: &str) -> bool {
        match member {
            "PlayPause" => self.playing = !self.playing,
            "Next" => self.track = (self.track + 1) % TRACKS.len(),
            "Previous" => self.track = (self.track + TRACKS.len() - 1) % TRACKS.len(),
            _ => return false,
        }

        true
    }
}

impl Service for Player {
    fn label(&self) -> &'static str {
        "mpris"
    }

    fn bus_name(&self) -> Option<&'static str> {
        Some(NAME)
    }

    fn system(&self) -> bool {
        false
    }

    fn handle(&mut self, bus: &mut Connection, msg: &Message) {
        if msg.kind != Kind::Call {
            return;
        }

        let member = msg.member.as_deref().unwrap_or("");

        if member == "GetAll" {
            let properties = if msg.body.first() == Some(&string(APPLICATION)) {
                vec![("DesktopEntry", string("journey-media-window"))]
            } else {
                self.properties()
            };
            bus.send(msg.reply(vec![props(properties)])).unwrap();
        } else if self.command(member) {
            log("mpris", member.to_lowercase());
            bus.send(msg.reply(vec![])).unwrap();
            bus.send(changed(OBJECT, PLAYER, self.properties()))
                .unwrap();
        } else {
            bus.send(msg.error("org.freedesktop.DBus.Error.UnknownMethod", member))
                .unwrap();
        }
    }
}
