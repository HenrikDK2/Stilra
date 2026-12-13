//! Keyboard-only shortcut recorders receive local aliases only while focused.

use stilra_journey::{Clock, Control, Input, Journey, Meta, Options};

const RECORDER: Meta = Meta {
    name: "recorder_side_buttons",
    risk: "thumb buttons fail to reach a keyboard-only recorder, leak into global key rules, or release in another window",
    doc: "docs/behavior/behavior-config.md#application-rules",
    paths: &["packages/wm/wm/src/input", "packages/wm/wm-core/src/config"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;
const KEY_F13: u32 = 183;
const KEY_F14: u32 = 184;

fn point(journey: &mut Journey, app: &str) {
    let [x, y, width, height] = journey.window(app).rect.expect("mapped");
    journey.input(Input::PointerTo {
        x: f64::from(x + width / 2),
        y: f64::from(y + height / 2),
    });
    journey.frames(1);
}

#[test]
fn recorder_side_buttons() {
    let options = Options {
        config:
            "app legacy {\n side-button-keys = yes\n}\napp other {\n exclusive-keys = F13, F14\n}\n"
                .into(),
        ..Options::default()
    };
    stilra_journey::run(&RECORDER, options, |journey| {
        let other = journey.add_client();
        journey.client(other).listen_for_input();
        journey.client(other).create_window("other", 0x10_20_30);
        journey.frames(2);
        let recorder = journey.add_client();
        journey.client(recorder).listen_for_input();
        journey.client(recorder).create_window("legacy", 0x30_20_10);
        journey.frames(2);
        point(journey, "legacy");

        for (code, key) in [(BTN_SIDE, KEY_F13), (BTN_EXTRA, KEY_F14)] {
            for down in [true, false] {
                journey.input(Input::Button { code, down });
                journey.roundtrip(recorder);
                assert_eq!(journey.client(recorder).take_input(), [(key, down)]);
            }
        }

        journey.roundtrip(other);
        assert!(journey.client(other).take_input().is_empty());
        journey.input(Input::Button {
            code: BTN_SIDE,
            down: true,
        });
        journey.roundtrip(recorder);
        assert_eq!(journey.client(recorder).take_input(), [(KEY_F13, true)]);
        journey.key("Super+Right");
        assert_eq!(journey.focused(), Some(journey.window("other").id));
        point(journey, "other");
        journey.client(other).take_input();
        journey.input(Input::Button {
            code: BTN_SIDE,
            down: false,
        });
        journey.roundtrip(other);
        assert!(journey.client(other).take_input().is_empty());

        for down in [true, false] {
            journey.input(Input::Button {
                code: BTN_SIDE,
                down,
            });
        }
        journey.roundtrip(other);
        assert_eq!(
            journey.client(other).take_input(),
            [(BTN_SIDE, true), (BTN_SIDE, false)]
        );
        journey
            .client(recorder)
            .create_window("discord", 0x30_20_10);
        journey.frames(2);
        point(journey, "discord");
        journey.client(recorder).take_input();
        for code in [BTN_SIDE, BTN_EXTRA] {
            for down in [true, false] {
                journey.input(Input::Button { code, down });
                journey.roundtrip(recorder);
                assert_eq!(journey.client(recorder).take_input(), [(code, down)]);
            }
        }
    });
}

stilra_journey::catalog!(RECORDER);
