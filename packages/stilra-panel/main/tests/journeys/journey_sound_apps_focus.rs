//! The row of a silent app keeps the keyboard when the app starts, and shows the same on every
//! monitor.

use super::journey_sound_apps::{AT_THIRTY, FIREFOX, SECOND, finish, near, open, open_list, row};
use stilra_fakes::pulse_answer::Event;
use stilra_journey::frame;
use stilra_journey::panel::{click, panel_control};
use stilra_journey::{BUTTON_LEFT, Journey, Meta, Options};

const KEYS: Meta = Meta {
    name: "sound_silent_app_keys",
    risk: "a silent app's row loses the keyboard when the app starts to play, or the next key \
           moves another app",
    doc: "docs/usage/panel-sound.md#which-apps-show",
    paths: &["packages/stilra-panel", "libs/services/pulse"],
    ..Meta::DEFAULT
};

const MONITORS: Meta = Meta {
    name: "sound_silent_app_monitors",
    risk: "the panels of two monitors show different levels for one silent app",
    doc: "docs/usage/panel-sound.md#which-apps-show",
    paths: &["packages/stilra-panel", "libs/services/pulse"],
    ..Meta::DEFAULT
};

#[test]
fn sound_silent_app_keys() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&KEYS, options, |journey: &mut Journey| {
        let mut case = open(journey, |_| ());
        // From the first row to Firefox, then one step down. The pointer rests on the tab.
        journey.key("Tab");
        journey.key("Down");
        journey.key("Left");
        let percent = |percent: u32| percent * 65_536 / 100;
        case.events
            .until(journey, "95 % kept for Firefox", |event| {
                matches!(event, Event::Entry { name, volume, .. }
                if name == FIREFOX && volume.abs_diff(percent(95)) <= 1)
            });
        let silent = journey.frame();

        assert!(case.fake.start_app("Firefox").abs_diff(percent(95)) <= 1);
        journey.until_frame("the row to light up", |f| {
            frame::max_difference(f, &silent, row(SECOND)) > 20
        });
        // The same row still has the keyboard and now moves the stream.
        journey.key("Left");
        case.events.until(journey, "90 % on the stream", |event| {
            matches!(event, Event::AppVolume(name, volume)
                if name == "Firefox" && volume.abs_diff(percent(90)) <= 1)
        });
        let others =
            |event: &Event| matches!(event, Event::AppVolume(name, _) if name != "Firefox");
        assert!(!case.events.pending().iter().any(others));
        finish(journey, &mut case);
    });
}

#[test]
fn sound_silent_app_monitors() {
    let options = Options {
        outputs: 2,
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&MONITORS, options, |journey: &mut Journey| {
        let mut case = open(journey, |_| ());
        let width = journey.frame().width as i32 / 2;
        let before = journey.frame();
        click(journey, (AT_THIRTY, SECOND), BUTTON_LEFT);
        case.events.until(
            journey,
            "the level kept for Firefox",
            |event| matches!(event, Event::Entry { volume, .. } if near(*volume)),
        );
        let first = journey.until_frame("the moved slider", |f| {
            frame::max_difference(f, &before, row(SECOND)) > 20
        });

        // The filled part and the knob; the wallpaper shines through the rest.
        let slider = |frame: &stilra_journey::Frame, left: i32| -> Vec<bool> {
            let lit = |x: i32| frame.rgb((left + x) as usize, SECOND as usize)[0] > 180;
            (300..435).map(lit).collect()
        };
        let expected = slider(&first, 0);
        assert!(expected.contains(&true) && expected.contains(&false));

        open_list(journey, width);
        let same = |frame: &stilra_journey::Frame| slider(frame, width) == expected;
        let second = journey.until_frame("the same level on the other monitor", same);
        journey.shot_frame("two-monitors", &second);
        finish(journey, &mut case);
    });
}

stilra_journey::catalog!(KEYS, MONITORS);
