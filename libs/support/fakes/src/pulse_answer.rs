//! What the fake Pulse server answers to each native-protocol command.

use crate::pulse_apps;
use crate::pulse_state::State;
use crate::pulse_wire::{event, number, string};

pub const GET_SERVER_INFO: u32 = 20;
pub const GET_SINK_INFO_LIST: u32 = 22;
pub const GET_SOURCE_INFO_LIST: u32 = 24;
pub const GET_SINK_INPUT_INFO_LIST: u32 = 30;
pub const GET_CLIENT_INFO: u32 = 27;
pub const GET_CLIENT_INFO_LIST: u32 = 28;
pub const SUBSCRIBE: u32 = 35;
pub const SET_SINK_VOLUME: u32 = 36;
pub const SET_SINK_INPUT_VOLUME: u32 = 37;
pub const SET_SINK_MUTE: u32 = 39;
pub const SET_SOURCE_MUTE: u32 = 40;
pub const SET_DEFAULT_SOURCE: u32 = 45;
pub const SET_SINK_INPUT_MUTE: u32 = 69;
pub const EXTENSION: u32 = 87;

/// A state change worth telling the test about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Volume(u32),
    SinkMuted(bool),
    SourceMuted(bool),
    PlaybackVolume(u32),
    DefaultSource(String),
    PlaybackMuted(bool),
    /// Level kept for the next stream of an application.
    Entry {
        name: String,
        volume: u32,
        muted: bool,
    },
    /// Level of a stream started with [`crate::pulse::Pulse::start_app`].
    AppVolume(String, u32),
    AppMuted(String, bool),
    /// The first source list read, with a `CLOCK_MONOTONIC` stamp.
    AudioSnapshot(u64),
    /// A command or argument the Python fake would have rejected with an assertion.
    Unexpected(String),
}

impl Event {
    /// The line the Python fake printed for this event, which the journey cases read.
    pub fn line(&self) -> String {
        match self {
            Self::Volume(volume) => format!("volume {volume}"),
            Self::SinkMuted(muted) => format!("sink muted={}", u8::from(*muted)),
            Self::SourceMuted(muted) => format!("source mic muted={}", u8::from(*muted)),
            Self::PlaybackVolume(volume) => format!("playback volume {volume}"),
            Self::DefaultSource(name) => format!("default source {name}"),
            Self::PlaybackMuted(muted) => format!("playback muted {}", u8::from(*muted)),
            Self::Entry {
                name,
                volume,
                muted,
            } => format!("entry {name} volume {volume} muted {}", u8::from(*muted)),
            Self::AppVolume(name, volume) => format!("app {name} volume {volume}"),
            Self::AppMuted(name, muted) => format!("app {name} muted {}", u8::from(*muted)),
            Self::AudioSnapshot(stamp) => format!("audio_snapshot {stamp}"),
            Self::Unexpected(reason) => format!("unexpected {reason}"),
        }
    }
}

/// Apply one command. Returns the reply payload, the change events to push to the client after
/// it, and the event to record; `Err` is an unexpected command.
pub type Outcome = Result<(Vec<u8>, Vec<Vec<u8>>, Option<Event>), String>;

fn tail_number(body: &[u8]) -> u32 {
    body.get(body.len().saturating_sub(4)..)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u32::from_be_bytes)
}

/// `Err` text for a request the server answers with an error instead of recording it.
pub const REFUSED: &str = "refused";

/// Index of the application stream a request names.
fn app_stream(state: &mut State, body: &[u8]) -> Option<u32> {
    let index = u32::from_be_bytes(body.get(1..5)?.try_into().ok()?);

    state.apps.stream(index).map(|stream| stream.index)
}

pub fn answer(state: &mut State, command: u32, body: &[u8]) -> Outcome {
    let config = state.config.clone();
    let none = |reply: Vec<u8>| Ok((reply, vec![], None));

    match command {
        8 => none(number(35)),
        9 => none(number(3)),
        GET_SERVER_INFO => none(state.server_info()),
        GET_SINK_INFO_LIST => none(state.sinks()),
        GET_SOURCE_INFO_LIST => none(state.sources()),
        GET_SINK_INPUT_INFO_LIST => none(state.sink_inputs()),
        GET_CLIENT_INFO => match state.apps.describe_client(tail_number(body)) {
            Some(client) => none(client),
            None => Err(REFUSED.into()),
        },
        GET_CLIENT_INFO_LIST => none(state.apps.list_clients()),
        SUBSCRIBE if body.len() == 5 && body[0] == b'L' => none(vec![]),
        SUBSCRIBE => Err("invalid subscription mask".into()),
        SET_SINK_VOLUME => {
            if body.len() < 10 || &body[body.len() - 10..body.len() - 8] != b"v\x02" {
                return Err(format!("sink volume body {body:?}"));
            }

            state.volume = tail_number(body);
            Ok((vec![], vec![], Some(Event::Volume(state.volume))))
        }
        SET_SINK_MUTE => {
            let valid = [
                [number(1), b"N0".to_vec()].concat(),
                [number(1), b"N1".to_vec()].concat(),
            ];
            if !valid.iter().any(|expected| expected == body) {
                return Err(format!("sink mute body {body:?}"));
            }
            state.sink_muted = body.ends_with(b"1");
            Ok((vec![], vec![], Some(Event::SinkMuted(state.sink_muted))))
        }
        SET_SOURCE_MUTE if config.microphone() => {
            let valid = [
                [number(10), b"N0".to_vec()].concat(),
                [number(10), b"N1".to_vec()].concat(),
            ];

            if !valid.iter().any(|expected| expected == body) {
                return Err(format!("source mute body {body:?}"));
            }

            state.source_writes += 1;

            if state.source_writes != 5 {
                state.muted = body.ends_with(b"1");
            }

            let changed = event(0x11, 10);
            Ok((vec![], vec![changed], Some(Event::SourceMuted(state.muted))))
        }
        EXTENSION => pulse_apps::extension(state, body).unwrap_or(Err(REFUSED.into())),
        SET_SINK_INPUT_VOLUME if app_stream(state, body).is_some() => {
            let index = app_stream(state, body).expect("checked above");
            pulse_apps::change_stream(state, index, Ok(tail_number(body)))
        }
        SET_SINK_INPUT_MUTE if app_stream(state, body).is_some() => {
            let index = app_stream(state, body).expect("checked above");
            pulse_apps::change_stream(state, index, Err(body.ends_with(b"1")))
        }
        SET_SINK_INPUT_VOLUME if config.dashboard => {
            if !body.starts_with(&[number(25), b"v\x02".to_vec()].concat()) || body.len() < 11 {
                return Err(format!("stream volume body {body:?}"));
            }

            state.stream_volume = u32::from_be_bytes(body[7..11].try_into().expect("four bytes"));
            Ok((
                vec![],
                vec![event(0x12, 25)],
                Some(Event::PlaybackVolume(state.stream_volume)),
            ))
        }
        SET_DEFAULT_SOURCE if config.device_list => {
            if body != string(b"mic") && body != string(b"usb-mic") {
                return Err(format!("default source body {body:?}"));
            }

            state.default_source = body[1..body.len() - 1].to_vec();
            let name = String::from_utf8_lossy(&state.default_source).into_owned();
            Ok((
                vec![],
                vec![event(0x17, 0)],
                Some(Event::DefaultSource(name)),
            ))
        }
        SET_SINK_INPUT_MUTE if config.dashboard => {
            let valid = [
                [number(25), b"0".to_vec()].concat(),
                [number(25), b"1".to_vec()].concat(),
            ];

            if !valid.iter().any(|expected| expected == body) {
                return Err(format!("stream mute body {body:?}"));
            }

            state.stream_muted = body.ends_with(b"1");
            Ok((
                vec![],
                vec![event(0x12, 25)],
                Some(Event::PlaybackMuted(state.stream_muted)),
            ))
        }
        _ => Err(format!("unexpected command {command}")),
    }
}

#[test]
fn sink_mute_tracks_only_the_fixture_output() {
    let mut state = State::new(crate::pulse_state::Config::default());
    let request = |index| [number(index), b"N1".to_vec()].concat();
    assert!(answer(&mut state, SET_SINK_MUTE, &request(10)).is_err());
    assert!(!state.sink_muted);
    let (_, _, event) = answer(&mut state, SET_SINK_MUTE, &request(1)).unwrap();
    assert_eq!(event, Some(Event::SinkMuted(true)));
    assert!(state.sink_muted);
}
