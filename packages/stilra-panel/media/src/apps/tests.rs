use super::owner::tests::Table;
use super::*;
use crate::Endpoint;
use std::collections::HashMap;
use stilra_pulse::AppClient;

pub(super) const THIRTY: u32 = 19_660;
/// Shown as "not known yet".
pub(super) const UNKNOWN: u16 = 999;
pub(super) const FULL: u32 = 65_536;

fn sound(name: &str) -> Identity {
    Identity {
        name: Some(name.into()),
        binary: Some(name.to_lowercase()),
        entry: Some(format!("sink-input-by-application-name:{name}")),
        ..Identity::default()
    }
}

pub(super) fn stream(index: u32, name: &str, level: u32) -> Endpoint {
    Endpoint {
        index,
        name: "Playback".into(),
        label: name.into(),
        volume: vec![level; 2],
        app: sound(name),
        ..Endpoint::default()
    }
}

pub(super) fn app(name: &str) -> Running {
    Running {
        key: name.to_lowercase(),
        label: name.into(),
        names: vec![name.into()],
        plays: true,
        ..Running::default()
    }
}

pub(super) fn client(index: u32, name: &str) -> AppClient {
    AppClient {
        index,
        app: sound(name),
    }
}

pub(super) struct List {
    pub(super) apps: Apps,
    pub(super) audio: Audio,
    table: Table,
}

impl List {
    /// An open list on PipeWire with Firefox and Spotify running, both at full level, and `streams` playing.
    pub(super) fn open(streams: Vec<Endpoint>) -> Self {
        let mut list = Self {
            apps: Apps::with_memory(Memory::at(None)),
            audio: Audio {
                session_managed: true,
                ..Audio::default()
            },
            table: Table(HashMap::new()),
        };
        list.play(streams);
        for name in ["Firefox", "Spotify"] {
            if list.audio.streams.iter().all(|stream| stream.label != name) {
                list.apps.told(&sound(name), &[FULL], false);
            }
        }
        list.apps.set_open(true);
        list.run(vec![app("Firefox"), app("Spotify")]);
        list
    }

    pub(super) fn run(&mut self, running: Vec<Running>) {
        self.apps.running = running;
        self.apps.rebuild(&self.audio, &self.table);
    }

    pub(super) fn play(&mut self, streams: Vec<Endpoint>) -> Vec<Fix> {
        self.audio.streams = streams;
        self.apps.follow(&self.audio, &self.table)
    }

    /// Label, stream and percent of every row.
    pub(super) fn rows(&self) -> Vec<(&str, Option<u32>, u16)> {
        self.apps
            .rows
            .iter()
            .map(|row| {
                let percent = row.percent().unwrap_or(UNKNOWN);
                (row.label.as_str(), row.stream, percent)
            })
            .collect()
    }

    pub(super) fn id(&self, label: &str) -> u32 {
        self.apps
            .rows
            .iter()
            .find(|row| row.label == label)
            .unwrap()
            .id
    }

    /// Moves the slider of a silent row, lets it go and gives the server's answer.
    fn set_silent(&mut self, label: &str, volume: u32, kept: Kept) -> Silent {
        let id = self.id(label);
        assert_eq!(self.apps.set(id, Some(volume), None), Some(Change::Silent));
        let mut sent = self.apps.unsent();
        assert_eq!(sent.len(), 1);
        if kept == Kept::Yes {
            self.apps.stored(&sent[0].app);
        }
        sent.remove(0)
    }
}

#[test]
fn a_choice_reaches_the_server_and_once_the_first_stream() {
    let mut list = List::open(vec![]);
    let silent = list.set_silent("Firefox", THIRTY, Kept::No);
    assert_eq!(silent.app.name.as_deref(), Some("Firefox"));
    assert_eq!(
        silent.app.entry.as_deref(),
        Some("sink-input-by-application-name:Firefox")
    );
    assert_eq!(
        (silent.volume.as_slice(), silent.muted),
        (&[THIRTY][..], false)
    );

    // The server ignored it.
    let fixes = list.play(vec![stream(9, "Firefox", FULL)]);
    assert_eq!(
        fixes,
        [Fix {
            index: 9,
            volume: vec![THIRTY; 2],
            mute: None
        }]
    );
    assert_eq!(
        list.rows()[0],
        ("Firefox", Some(9), 30),
        "the slider does not jump"
    );

    // The write arrived. Then the app raises its own volume: that stands.
    list.play(vec![stream(9, "Firefox", THIRTY)]);
    assert!(list.play(vec![stream(9, "Firefox", FULL)]).is_empty());
    assert!(list.play(vec![]).is_empty());
    assert!(list.play(vec![stream(10, "Firefox", FULL)]).is_empty());
}

#[test]
fn a_level_the_server_kept_is_not_written_again() {
    for kept in [Kept::No, Kept::Yes] {
        let mut list = List::open(vec![]);
        list.set_silent("Firefox", THIRTY, kept);
        assert!(list.play(vec![stream(9, "Firefox", THIRTY + 1)]).is_empty());
    }

    // It keeps the level, so another one comes from the app itself or another mixer.
    let mut list = List::open(vec![]);
    list.set_silent("Firefox", THIRTY, Kept::Yes);
    assert!(list.play(vec![stream(9, "Firefox", 500)]).is_empty());
}

#[test]
fn a_wrong_guess_of_the_entry_is_made_good_on_the_first_stream() {
    let mut list = List::open(vec![]);
    list.apps.running[0].pids = vec![40];
    list.set_silent("Firefox", THIRTY, Kept::Yes);
    list.table.0.insert(40, (1, "game"));
    let mut first = stream(9, "Mozilla Audio", FULL);
    first.app.pid = Some(40);
    first.app.binary = None;
    first.app.entry = Some("sink-input-by-media-role:game".into());
    assert_eq!(list.play(vec![first]).len(), 1);
    // The real entry is known from now on.
    let known = &list.apps.memory.apps[0];
    assert_eq!(
        known.entry.as_deref(),
        Some("sink-input-by-media-role:game")
    );
}

#[test]
fn a_choice_holds_after_the_list_closed_and_for_every_channel() {
    let mut list = List::open(vec![]);
    list.set_silent("Firefox", THIRTY, Kept::No);
    list.apps.set_open(false);
    let mut surround = stream(9, "Firefox", THIRTY);
    surround.volume = vec![THIRTY, THIRTY, 0, 0, 0, 0];
    assert_eq!(list.play(vec![surround]).len(), 1);
    assert!(list.apps.rows.is_empty(), "a closed list builds nothing");
}

#[test]
fn mute_amplification_and_balance_survive_silence() {
    let mut loud = stream(7, "Spotify", 0);
    loud.volume = vec![98_304, 49_152];
    let mut list = List::open(vec![loud]);
    list.play(vec![]);
    assert_eq!(list.rows()[0], ("Spotify", None, 150));

    let id = list.id("Spotify");
    assert_eq!(list.apps.set(id, None, Some(true)), Some(Change::Silent));
    let silent = list.apps.unsent().remove(0);
    assert_eq!((silent.volume, silent.muted), (vec![98_304, 49_152], true));

    let silent = list.set_silent("Spotify", 40_000, Kept::No);
    assert_eq!((silent.volume, silent.muted), (vec![40_000, 20_000], true));
}

#[test]
fn a_drag_survives_start_stop_and_quit() {
    let mut list = List::open(vec![]);
    let id = list.id("Firefox");
    list.set_silent("Firefox", THIRTY, Kept::No);
    list.play(vec![stream(9, "Firefox", THIRTY)]);
    // The same row now writes to the stream.
    assert_eq!(list.apps.set(id, Some(500), None), Some(Change::Stream(9)));
    list.play(vec![]);
    assert_eq!(list.apps.set(id, Some(500), None), Some(Change::Silent));
    list.run(vec![]);
    assert_eq!(list.apps.set(id, Some(500), None), None);
}

#[test]
fn a_new_pipewire_stream_shows_the_level_before_it_is_known() {
    let mut list = List::open(vec![stream(7, "Firefox", THIRTY)]);
    list.play(vec![]);
    let mut starting = stream(9, "Firefox", 0);
    starting.unsettled = true;
    list.play(vec![starting]);
    assert_eq!(list.rows()[0], ("Firefox", Some(9), 30));
    // A zero that stays is the app's level.
    list.play(vec![stream(9, "Firefox", 0)]);
    assert_eq!(list.rows()[0], ("Firefox", Some(9), 0));
}

#[test]
fn a_server_that_restarts_applies_the_choice_to_a_reused_index() {
    let mut list = List::open(vec![stream(9, "Spotify", THIRTY)]);
    list.set_silent("Firefox", THIRTY, Kept::No);
    list.play(vec![]);
    assert_eq!(list.play(vec![stream(9, "Firefox", FULL)]).len(), 1);
}

#[test]
fn a_shared_role_does_not_hand_a_choice_to_another_app() {
    let mut list = List::open(vec![]);
    let role = Some("sink-input-by-media-role:video".to_owned());
    list.set_silent("Firefox", THIRTY, Kept::No);
    list.apps.choices[0].entry.clone_from(&role);
    let mut other = stream(9, "vlc", FULL);
    other.app.entry = role;
    assert!(list.play(vec![other]).is_empty());
    assert_eq!(list.play(vec![stream(10, "Firefox", FULL)]).len(), 1);
}

#[test]
fn a_new_pipewire_stream_gets_the_chosen_balance() {
    let mut spotify = stream(7, "Spotify", 0);
    spotify.volume = vec![40_000, 20_000];
    let mut list = List::open(vec![spotify]);
    list.play(vec![]);
    list.set_silent("Spotify", 20_000, Kept::No);
    // The server lists the stream before its level, so the choice is written again.
    let mut starting = stream(9, "Spotify", 0);
    starting.unsettled = true;
    assert_eq!(list.play(vec![starting])[0].volume, [20_000, 10_000]);
}

#[test]
fn a_drag_reaches_the_server_once_when_it_ends() {
    let mut list = List::open(vec![]);
    let id = list.id("Firefox");
    for level in [60_000, 40_000, THIRTY] {
        list.apps.set(id, Some(level), None);
    }
    let sent = list.apps.unsent();
    assert_eq!((sent.len(), sent[0].volume.as_slice()), (1, &[THIRTY][..]));
    assert!(list.apps.unsent().is_empty());

    // The app starts under the held slider: its stream gets the level, the store nothing.
    list.apps.set(id, Some(500), None);
    assert_eq!(list.play(vec![stream(9, "Firefox", THIRTY)]).len(), 1);
    assert!(list.apps.unsent().is_empty());
}

#[test]
fn a_level_nobody_knows_is_asked_for_once_and_not_made_up() {
    let mut list = List::open(vec![]);
    list.run(vec![app("Firefox"), app("Amberol")]);
    assert_eq!(list.rows()[1], ("Amberol", None, UNKNOWN));
    let asked = list.apps.unknown();
    assert_eq!(asked.len(), 1);
    assert!(list.apps.unknown().is_empty());

    list.apps.told(&asked[0], &[THIRTY; 8], true);
    list.play(vec![]);
    assert_eq!(list.rows()[1], ("Amberol", None, 30));

    // Muting an app of unknown level leaves the level to the session manager.
    list.run(vec![app("Lollypop")]);
    let id = list.id("Lollypop");
    list.apps.set(id, None, Some(true));
    let sent = list.apps.unsent().remove(0);
    assert!(sent.volume.is_empty() && sent.muted);
    let fixes = list.play(vec![stream(9, "Lollypop", FULL)]);
    assert!(fixes[0].volume.is_empty() && fixes[0].mute == Some(true));
}

#[test]
fn a_kept_level_stays_on_the_slider() {
    let mut list = List::open(vec![]);
    list.set_silent("Firefox", THIRTY, Kept::Yes);
    for _ in 0..10 {
        list.play(vec![]);
        assert_eq!(list.rows()[0], ("Firefox", None, 30));
    }
}

mod ownership;
