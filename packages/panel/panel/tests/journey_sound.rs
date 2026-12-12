//! The Sound drawer writes what the user does to PulseAudio: the output slider, the
//! microphone chosen in the device list, an application's volume and mute.

use stilra_fakes::pulse::{Pulse, PulseConfig};
use stilra_fakes::pulse_answer::Event;
use stilra_fakes::pulse_state::Mic;
use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{Events, click, panel_control, pulse_socket};
use stilra_journey::{BUTTON_LEFT, Clock, Control, Input, Journey, Meta, Options, Pixels};

const PANEL_SOUND: Meta = Meta {
    name: "panel_sound",
    risk: "the Sound slider writes the wrong volume, the device list does not select the \
           microphone, or an application's volume or mute never reaches Pulse",
    doc: "docs/behavior/behavior-panel.md#dashboard-and-system-popovers",
    paths: &["packages/panel/panel", "libs/services/pulse"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey panel_sound.py (device and application controls against the \
                Pulse fake; scrolling, tooltips and the media card not ported)",
};

const SPEAKER: (i32, i32) = (36, 688);
/// 80% along the first output row's level track (drawer/card.rs `level_track`).
const SLIDER: (i32, i32) = (402, 595);
const MICROPHONE: (i32, i32) = (170, 764);
const APPLICATIONS: (i32, i32) = (358, 534);
const STREAM_SLIDER: (i32, i32) = (402, 576);
const STREAM_ICON: (i32, i32) = (112, 576);
const DRAWER: Rect = [80, 500, 420, 300];
/// 80% of the Pulse volume range (65536 is 100%) and the width of 2% of it.
const EIGHTY: u32 = 52_429;
const SLACK: u32 = 1_400;

fn near(volume: u32) -> bool {
    volume.abs_diff(EIGHTY) <= SLACK
}

#[test]
fn panel_sound() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&PANEL_SOUND, options, |journey: &mut Journey| {
        let config = PulseConfig {
            mic: Mic::Live,
            dashboard: true,
            device_list: true,
            preview: None,
        };

        let fake = Pulse::start(&pulse_socket(), config, false).expect("start the Pulse fake");
        let mut events = Events::forward(move || fake.next_event());
        let panel = journey.launch(env!("CARGO_BIN_EXE_panel"), &[]);
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("the speaker button", |f| {
            f.pixels([24, 676, 24, 24])
                .filter(|&(_, _, p): &(i32, i32, [u8; 3])| p[0] > 150)
                .count()
                > 15
        });

        // Opposite wheel steps should return to the original 50% volume.
        journey.input(Input::PointerTo {
            x: f64::from(SPEAKER.0),
            y: f64::from(SPEAKER.1),
        });
        journey.frames(2);
        for (notches, percent) in [(1, 55), (-1, 50)] {
            journey.input(Input::Wheel { notches });
            let Event::Volume(raw) = events.until(journey, "speaker wheel step", |_| true) else {
                panic!("wheel did not adjust output volume");
            };
            assert_eq!(raw * 100 / 65_536, percent, "displayed volume after wheel");
        }

        // The Sound icon opens the full Devices card; the output slider writes the volume.
        click(journey, SPEAKER, BUTTON_LEFT);
        let closed = journey.frame();
        journey.until_frame("the Sound devices card", |f| {
            frame::max_difference(f, &closed, DRAWER) > 20
        });
        click(journey, SLIDER, BUTTON_LEFT);
        events.until(
            journey,
            "the slider volume",
            |e| matches!(e, Event::Volume(volume) if near(*volume)),
        );

        // The device list selects the microphone as the default source.
        click(journey, MICROPHONE, BUTTON_LEFT);
        events.until(journey, "the microphone to become the default", |e| {
            *e == Event::DefaultSource("mic".into())
        });

        // An application's slider and mute reach its stream.
        let devices = journey.frame();
        click(journey, APPLICATIONS, BUTTON_LEFT);
        journey.until_frame("the Applications tab", |f| {
            frame::max_difference(f, &devices, DRAWER) > 20
        });
        click(journey, STREAM_SLIDER, BUTTON_LEFT);
        events.until(
            journey,
            "the application's volume",
            |e| matches!(e, Event::PlaybackVolume(volume) if near(*volume)),
        );
        click(journey, STREAM_ICON, BUTTON_LEFT);
        events.until(journey, "the application's mute", |e| {
            *e == Event::PlaybackMuted(true)
        });
        assert!(
            !events
                .pending()
                .iter()
                .any(|e| matches!(e, Event::Unexpected(_))),
            "the panel sent only commands the fake knows"
        );
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
}

const PANEL_MIC: Meta = Meta {
    name: "panel_microphone_cue",
    risk: "the dashboard microphone goes silent on successful toggles or plays a cue when \
           Pulse keeps the previous state",
    doc: "docs/behavior/behavior-surfaces.md#osd",
    paths: &[
        "packages/panel/panel",
        "packages/panel/panel-media",
        "libs/services/pulse",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

#[test]
fn panel_microphone_cue() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&PANEL_MIC, options, |journey: &mut Journey| {
        use stilra_journey::panel::{write, xdg};
        let fake = Pulse::start(
            &pulse_socket(),
            PulseConfig {
                mic: Mic::Live,
                dashboard: true,
                ..PulseConfig::default()
            },
            false,
        )
        .expect("start the Pulse fake");
        let mut events = Events::forward(move || fake.next_event());
        let home = journey.home();
        let log = home.join("cues");
        let sounds = xdg("XDG_DATA_HOME").join("sounds/freedesktop/stereo");
        for name in ["device-added.wav", "device-removed.wav"] {
            write(&sounds, name, "fixture");
        }
        // A non-executable file is not an installed player.
        write(&home, "pw-play", "placeholder");
        stilra_journey::lockgreet::executable(
            &home.join("paplay"),
            "#!/bin/sh\nprintf '%s\\n' \"${1##*/}\" >> \"$HOME/cues\"\n",
        );
        journey.launch_env(
            env!("CARGO_BIN_EXE_panel"),
            &[],
            &[("PATH", home.to_str().unwrap())],
        );
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("speaker", |f| {
            f.pixels([24, 676, 24, 24]).any(|(_, _, p)| p[0] > 150)
        });
        click(journey, (36, 716), BUTTON_LEFT);
        journey.until_frame("dashboard microphone", |f| f.rgb(170, 658)[0] > 180);
        assert!(!log.exists(), "no startup cue");

        let mut expected = String::new();
        // On the fifth write the fake acknowledges the command but stays unmuted.
        for (i, muted) in [true, false, true, false, false, true]
            .into_iter()
            .enumerate()
        {
            click(journey, (114, 658), BUTTON_LEFT);
            events.until(journey, "microphone toggle", |e| {
                *e == Event::SourceMuted(muted)
            });
            if i != 4 {
                expected.push_str(if muted {
                    "device-removed.wav\n"
                } else {
                    "device-added.wav\n"
                });
                journey.until("confirmed microphone cue", |_| {
                    std::fs::read_to_string(&log).is_ok_and(|text| text == expected)
                });
            }
        }
        assert_eq!(std::fs::read_to_string(&log).unwrap(), expected);
    });
}

stilra_journey::catalog!(PANEL_SOUND, PANEL_MIC);
