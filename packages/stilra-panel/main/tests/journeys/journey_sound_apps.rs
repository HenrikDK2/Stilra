//! The Applications list of the Sound card shows running apps that are silent, and what the
//! user sets there counts from the first sample they play.

use std::sync::Arc;
use stilra_fakes::pulse::{Pulse, PulseConfig};
use stilra_fakes::pulse_answer::Event;
use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{Events, click, panel_control, pulse_socket, write, xdg};
use stilra_journey::{BUTTON_LEFT, Control, Input, Journey, Meta, Options, Pixels};

const KEPT: Meta = Meta {
    name: "sound_silent_app",
    risk: "a running app that plays nothing is missing from the Applications list, its slider \
           does not reach the sound server, or its row jumps when it starts to play",
    doc: "docs/usage/panel-sound.md#which-apps-show",
    paths: &["packages/stilra-panel", "libs/services/pulse"],
    ..Meta::DEFAULT
};

const FALLBACK: Meta = Meta {
    name: "sound_silent_app_fallback",
    risk: "on a server that keeps no levels, the level set for a silent app is lost or written \
           over and over against the app",
    doc: "docs/usage/panel-sound.md#how-the-level-is-kept",
    paths: &["packages/stilra-panel", "libs/services/pulse"],
    ..Meta::DEFAULT
};

const UNKNOWN: Meta = Meta {
    name: "sound_unknown_level",
    risk: "a silent app whose level nobody can tell shows a made-up number, or its slider does \
           nothing",
    doc: "docs/usage/panel-sound.md#how-the-level-is-kept",
    paths: &["packages/stilra-panel", "libs/services/pulse"],
    ..Meta::DEFAULT
};

const SPEAKER: (i32, i32) = (36, 688);
const APPLICATIONS: (i32, i32) = (358, 534);
const DRAWER: Rect = [80, 500, 420, 300];
/// Rows of the list, 40 px apart, and 30 % along a level track.
const FIRST: i32 = 576;
pub(super) const SECOND: i32 = 616;
pub(super) const AT_THIRTY: i32 = 344;
const MUTE: i32 = 112;
const THIRTY: u32 = 19_660;
const SLACK: u32 = 1_400;

const PLAYBACK: u32 = 1 | 2 | 4 | 128;
const CLIENTS: u32 = 32;
pub(super) const FIREFOX: &str = "sink-input-by-application-name:Firefox";

pub(super) fn near(volume: u32) -> bool {
    volume.abs_diff(THIRTY) <= SLACK
}

pub(super) struct Case {
    pub(super) fake: Arc<Pulse>,
    pub(super) events: Events<Event>,
    panel: usize,
}

/// Open windows: a browser, a music player that plays, a video player, and an editor that
/// makes no sound.
pub(super) fn open(journey: &mut Journey, prepare: impl FnOnce(&Pulse)) -> Case {
    let entries = xdg("XDG_DATA_HOME").join("applications");
    for (id, name, categories) in [
        ("firefox", "Firefox", "Network;WebBrowser;"),
        ("spotify", "Spotify", "Audio;Music;Player;AudioVideo;"),
        ("mpv", "mpv", "AudioVideo;Video;Player;"),
        ("editor", "Editor", "Utility;TextEditor;"),
    ] {
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=true\nCategories={categories}\n"
        );
        write(&entries, &format!("{id}.desktop"), &entry);
        let client = journey.add_client();
        journey.client(client).create_window(id, 0x30_70_a0);
    }
    journey.until("the windows", |j| j.windows().len() == 4);

    let fake = Pulse::start(&pulse_socket(), PulseConfig::default(), false);
    let fake = Arc::new(fake.expect("start the Pulse fake"));
    prepare(&fake);
    fake.start_app("Spotify");
    let source = fake.clone();
    let events = Events::forward(move || source.next_event());
    let panel = journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
    journey.until("the panel", |j| j.layer("panel").is_some());
    journey.until_frame("the speaker button", |f| {
        let lit = |&(_, _, pixel): &(i32, i32, [u8; 3])| pixel[0] > 150;
        f.pixels([24, 676, 24, 24]).filter(lit).count() > 15
    });
    assert_eq!(
        fake.subscription(),
        PLAYBACK,
        "a closed card follows no clients"
    );

    open_list(journey, 0);
    journey.until("the open list follows clients", |_| {
        fake.subscription() == PLAYBACK | CLIENTS
    });

    Case {
        fake,
        events,
        panel,
    }
}

/// Opens the Applications list of the panel whose monitor starts at `left`.
pub(super) fn open_list(journey: &mut Journey, left: i32) {
    let at = |(x, y): (i32, i32)| (left + x, y);
    let [x, y, width, height] = DRAWER;
    let drawer = [left + x, y, width, height];

    let closed = journey.frame();
    click(journey, at(SPEAKER), BUTTON_LEFT);
    journey.until_frame("the Sound card", |f| {
        frame::max_difference(f, &closed, drawer) > 20
    });
    let devices = journey.frame();
    click(journey, at(APPLICATIONS), BUTTON_LEFT);
    journey.until_frame("the Applications tab", |f| {
        frame::max_difference(f, &devices, drawer) > 20
    });
}

pub(super) fn finish(journey: &mut Journey, case: &mut Case) {
    let unexpected = |event: &Event| matches!(event, Event::Unexpected(_));
    let pending = case.events.pending();
    assert!(!pending.iter().any(unexpected), "{pending:?}");
    assert!(journey.app(case.panel).exited().is_none(), "the panel runs");
}

/// Pixels of a row's name, mute button and track.
pub(super) fn row(y: i32) -> Rect {
    [98, y - 16, 380, 32]
}

#[test]
fn sound_silent_app() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&KEPT, options, |journey: &mut Journey| {
        let mut case = open(journey, |_| ());
        // Spotify plays and comes first; Firefox and mpv are silent; the editor is not listed.
        let listed = journey.frame();
        journey.shot_frame("one-playing-two-silent", &listed);

        click(journey, (AT_THIRTY, SECOND), BUTTON_LEFT);
        case.events
            .until(journey, "the level kept for Firefox", |event| {
                matches!(event, Event::Entry { name, volume, muted: false }
                if name == FIREFOX && near(*volume))
            });
        journey.pointer_to(700.0, 300.0);
        let silent = journey.until_frame("the moved slider", |f| {
            frame::max_difference(f, &listed, row(SECOND)) > 20
        });

        // Its first sample has the level, and the row keeps its place and slider.
        assert!(
            near(case.fake.start_app("Firefox")),
            "the first stream is at 30 %"
        );
        let playing = journey.until_frame("the row to light up", |f| {
            frame::max_difference(f, &silent, row(SECOND)) > 20
        });
        let track: Rect = [300, SECOND - 16, 180, 32];
        assert!(
            frame::max_difference(&playing, &silent, track) <= 4,
            "the slider does not jump"
        );
        assert!(frame::max_difference(&playing, &silent, row(FIRST)) <= 4);
        journey.shot_frame("both-playing", &playing);

        // A drag goes on while the app stops: from the stream to the kept level.
        journey.pointer_to(f64::from(AT_THIRTY), f64::from(SECOND));
        journey.frames(2);
        let button = |down| Input::Button {
            code: BUTTON_LEFT,
            down,
        };
        journey.input(button(true));
        case.events.until(
            journey,
            "the stream's level",
            |event| matches!(event, Event::AppVolume(name, _) if name == "Firefox"),
        );
        case.fake.stop_app("Firefox");
        journey.until_frame("the row to dim under the drag", |f| {
            frame::max_difference(f, &playing, [128, SECOND - 16, 150, 32]) > 20
        });
        journey.pointer_to(f64::from(AT_THIRTY + 40), f64::from(SECOND));
        journey.frames(4);
        let kept = |event: &Event| matches!(event, Event::Entry { volume, .. } if !near(*volume));
        assert!(
            !case.events.pending().iter().any(kept),
            "nothing is kept mid-drag"
        );
        journey.input(button(false));
        case.events
            .until(journey, "the drag to reach the kept level", |event| {
                matches!(event, Event::Entry { name, volume, .. }
                if name == FIREFOX && *volume > THIRTY + SLACK)
            });

        click(journey, (MUTE, SECOND), BUTTON_LEFT);
        case.events.until(journey, "the silent app muted", |event| {
            matches!(event, Event::Entry { name, muted: true, volume }
                if name == FIREFOX && *volume > THIRTY)
        });

        // An app that connects to the server can play after all and joins the list.
        let before = journey.frame();
        case.fake.connect_app("Editor");
        journey.until_frame("the editor's row", |f| {
            frame::max_difference(f, &before, row(SECOND + 80)) > 20
        });

        journey.key("Escape");
        let fake = case.fake.clone();
        journey.until("a closed card follows no clients", |_| {
            fake.subscription() == PLAYBACK
        });
        finish(journey, &mut case);
    });
}

#[test]
fn sound_silent_app_fallback() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&FALLBACK, options, |journey: &mut Journey| {
        let mut case = open(journey, Pulse::without_restore);
        click(journey, (AT_THIRTY, SECOND), BUTTON_LEFT);
        journey.frames(4);
        journey.key("Escape");
        let fake = case.fake.clone();
        journey.until("the card to close", |_| fake.subscription() == PLAYBACK);

        // The server starts it at full level; the panel sets it at once, card closed.
        assert_eq!(case.fake.start_app("Firefox"), 65_536);
        case.events.until(journey, "the choice on the first stream", |event| {
            matches!(event, Event::AppVolume(name, volume) if name == "Firefox" && near(*volume))
        });

        // From then on the app's level is its own.
        case.fake.stop_app("Firefox");
        case.fake.start_app("Firefox");
        journey.frames(10);
        let again = |event: &Event| matches!(event, Event::AppVolume(..));
        assert!(!case.events.pending().iter().any(again), "applied once");
        finish(journey, &mut case);
    });
}

#[test]
fn sound_unknown_level() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&UNKNOWN, options, |journey: &mut Journey| {
        // PipeWire without a daemon to ask: the levels of silent apps stay unknown.
        let mut case = open(journey, Pulse::as_pipewire);
        let unknown = journey.frame();
        journey.shot_frame("not-known-yet", &unknown);
        let note: Rect = [210, SECOND - 10, 90, 20];
        let lit = |frame: &stilra_journey::Frame| {
            let glyph = |&(_, _, pixel): &(i32, i32, [u8; 3])| pixel[0] > 90;
            frame.pixels(note).filter(glyph).count()
        };
        assert!(lit(&unknown) > 40, "the note stands beside the name");

        click(journey, (AT_THIRTY, SECOND), BUTTON_LEFT);
        journey.until_frame("the note to go with the first choice", |f| lit(f) == 0);
        case.fake.start_app("Firefox");
        case.events.until(journey, "the choice on the first stream", |event| {
            matches!(event, Event::AppVolume(name, volume) if name == "Firefox" && near(*volume))
        });
        finish(journey, &mut case);
    });
}

stilra_journey::catalog!(KEPT, FALLBACK, UNKNOWN);
