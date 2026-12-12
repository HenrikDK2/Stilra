//! A volume key press raises the default sink by one step, writes it to Pulse and
//! shows the indicator.

use stilra_fakes::pulse::{Pulse, PulseConfig};
use stilra_fakes::pulse_answer::Event;
use stilra_fakes::pulse_state::Mic;
use stilra_journey::frame;
use stilra_journey::panel::{Events, pulse_socket};
use stilra_journey::{Clock, Control, Journey, Meta, Options};

const OSD_VOLUME: Meta = Meta {
    name: "osd_volume",
    risk: "a volume key press writes the wrong volume to the sound server, takes the step \
           from a stale reading, or shows no indicator",
    doc: "docs/behavior/behavior-surfaces.md#osd",
    paths: &[
        "packages/on-screen-display/osd",
        "libs/facade/app/src/overlay",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey shell_cases.py osd 'volume key changes volume and shows the \
                indicator' (Pulse fake; the golden pixels, Caps Lock and brightness keys not \
                ported)",
};

/// The fake's sink starts at half of 65536; one 5 % step, rounded down.
const FIFTY_FIVE: u32 = 36_044;

#[test]
fn osd_volume() {
    stilra_journey::run(&OSD_VOLUME, Options::default(), |journey: &mut Journey| {
        let config = PulseConfig {
            mic: Mic::Live,
            dashboard: false,
            device_list: false,
            preview: None,
        };

        let fake = Pulse::start(&pulse_socket(), config, false).expect("start the Pulse fake");
        let mut events = Events::forward(move || fake.next_event());
        journey.freeze_apps(true);
        let before = journey.frame();
        journey.launch(env!("CARGO_BIN_EXE_osd"), &["volume-up"]);

        events.until(journey, "the stepped volume", |e| {
            *e == Event::Volume(FIFTY_FIVE)
        });
        let shown = journey.until_frame("the volume indicator", |f| {
            frame::changed(f, &before, 8).is_some()
        });
        let [x, y, width, height] = frame::changed(&shown, &before, 8).expect("an indicator");
        assert!(
            width > 20 && height > 20 && x + width / 2 > 400 && y > 400,
            "the indicator sits low on the screen: {x},{y} {width}x{height}"
        );

        // Sink notifications can lag behind successive key presses.
        for (command, expected) in [
            ("volume-up", Event::Volume(39_321)), // 60%
            ("mute", Event::SinkMuted(true)),
            ("volume-down", Event::Volume(FIFTY_FIVE)),
            ("mute", Event::SinkMuted(false)),
        ] {
            let client = journey.launch(env!("CARGO_BIN_EXE_osd"), &[command]);
            assert!(journey.until_exit(client), "forward {command}");
            let next = events.until(journey, "the next audio key", |_| true);
            assert_eq!(next, expected, "{command} before sink notification");
        }
    });
}

stilra_journey::catalog!(OSD_VOLUME);
