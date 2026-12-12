//! Evdev boundary tests: the fake composite device uses the same event classes as KMS.
use stilra_input::{Event, Raw, codes::EV_KEY};
use wm_input::devices::{Devices, Spec};

#[test]
fn composite_device_delivers_each_extended_key_and_mouse_button_once() {
    let mut devices = Devices::default();
    let id = devices.add("keyboard with a pointer", Spec::KeyboardMouse);
    let mut events = Vec::new();
    for code in [
        0x290,
        0x113,
        0x247,
        0x100,
        0x130,
        0x14b,
        0x220,
        0x2c0,
        u16::MAX,
    ] {
        for value in [1, 2, 0] {
            devices.feed(
                id,
                Raw {
                    time_us: 0,
                    kind: EV_KEY,
                    code,
                    value,
                },
                &mut |event, _| events.push(event),
            );
        }
    }

    assert_eq!(
        events,
        [
            Event::Key {
                code: 0x290,
                down: true
            },
            Event::Key {
                code: 0x290,
                down: false
            },
            Event::Button {
                code: 0x113,
                down: true
            },
            Event::Button {
                code: 0x113,
                down: false
            },
            Event::Key {
                code: 0x247,
                down: true
            },
            Event::Key {
                code: 0x247,
                down: false
            },
        ]
    );
}
