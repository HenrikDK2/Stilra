//! Keyboard-only shortcut recorders receive local aliases only while focused.

use stilra_journey::{Control, Journey, Meta, Options};

const RECORDER: Meta = Meta {
    name: "recorder_side_buttons",
    risk: "thumb buttons fail to reach a keyboard-only recorder, leak into global key rules, or release in another window",
    doc: "docs/usage/configuration.md#application-rules",
    paths: &[
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/settings/src/config",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/state/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;
const KEY_F13: u32 = 183;
const KEY_F14: u32 = 184;

fn point(journey: &mut Journey, app: &str) {
    let [x, y, width, height] = journey.window(app).rect.expect("mapped");
    journey.pointer_to(x + width / 2, y + height / 2);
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
                journey.button(code, down);
                journey.roundtrip(recorder);
                assert_eq!(journey.client(recorder).take_input(), [(key, down)]);
            }
        }

        journey.roundtrip(other);
        assert!(journey.client(other).take_input().is_empty());
        journey.button(BTN_SIDE, true);
        journey.roundtrip(recorder);
        assert_eq!(journey.client(recorder).take_input(), [(KEY_F13, true)]);
        journey.key("Super+Right");
        assert_eq!(journey.focused(), Some(journey.window("other").id));
        point(journey, "other");
        journey.client(other).take_input();
        journey.button(BTN_SIDE, false);
        journey.roundtrip(other);
        assert!(journey.client(other).take_input().is_empty());

        for down in [true, false] {
            journey.button(BTN_SIDE, down);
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
                journey.button(code, down);
                journey.roundtrip(recorder);
                assert_eq!(journey.client(recorder).take_input(), [(code, down)]);
            }
        }
    });
}

stilra_journey::catalog!(RECORDER);
