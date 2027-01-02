use super::*;
use stilra_input::{Raw, codes::*};
use wm::testing::internals::input::input_devices::apply::DeviceApplyState as _;
use wm::testing::internals::input::input_devices::lifecycle::DeviceLifecycleState as _;
use wm_input::devices::{PadGeometry, Spec};

fn button(down: bool) -> Raw {
    Raw {
        kind: EV_KEY,
        code: BTN_LEFT,
        value: i32::from(down),
        ..Raw::default()
    }
}

#[stilra_unit::test]
fn unplug_retires_only_the_removed_routed_mouse_and_id_can_be_reused() {
    for first in 0..2 {
        let mut fixture = Fixture::new();
        let ids =
            ["one", "two"].map(|name| fixture.harness.state.add_input_device(name, Spec::Mouse));
        for id in ids {
            fixture.harness.state.device_records(id, &[button(true)]);
        }
        fixture.pump();
        assert_eq!(fixture.buttons(0), [(LEFT, true)]);
        fixture.harness.state.remove_input_device(ids[first]);
        fixture.pump();
        assert!(fixture.buttons(0).is_empty());
        fixture.harness.state.remove_input_device(ids[1 - first]);
        fixture.pump();
        assert_eq!(fixture.buttons(0), [(LEFT, false)]);
        let id = fixture
            .harness
            .state
            .add_input_device("replacement", Spec::Mouse);
        fixture
            .harness
            .state
            .device_records(id, &[button(true), button(false)]);
        fixture.pump();
        assert_eq!(fixture.buttons(0), [(LEFT, true), (LEFT, false)]);
    }
}

#[stilra_unit::test]
fn unplug_does_not_release_a_virtual_pointer_hold() {
    let mut fixture = Fixture::new();
    let id = fixture.harness.state.add_input_device("mouse", Spec::Mouse);
    let pointer = fixture.pointer(0);
    fixture.harness.state.device_records(id, &[button(true)]);
    pointer.button(1, LEFT, wl_pointer::ButtonState::Pressed);
    fixture.pump();
    assert_eq!(fixture.buttons(0), [(LEFT, true)]);
    fixture.harness.state.remove_input_device(id);
    fixture.pump();
    assert!(fixture.buttons(0).is_empty());
    pointer.button(2, LEFT, wl_pointer::ButtonState::Released);
    fixture.pump();
    assert_eq!(fixture.buttons(0), [(LEFT, false)]);
}

#[stilra_unit::test]
fn reset_retires_the_touchpad_decoder_click_before_fresh_input() {
    let mut fixture = Fixture::new();
    let id = fixture.harness.state.add_input_device(
        "touchpad",
        Spec::Touchpad(PadGeometry {
            minimum_x: 0,
            width: 1000,
            vertical: None,
            units_per_mm_x: 10,
            units_per_mm_y: 10,
        }),
    );
    fixture.harness.state.device_records(id, &[button(true)]);
    fixture.pump();
    fixture.harness.state.reset_input();
    fixture.pump();
    assert_eq!(fixture.buttons(0), [(LEFT, true), (LEFT, false)]);
    fixture
        .harness
        .state
        .device_records(id, &[button(true), button(false)]);
    fixture.pump();
    assert_eq!(fixture.buttons(0), [(LEFT, true), (LEFT, false)]);
    assert_eq!(fixture.harness.state.seat.pointer_focus.buttons_held, 0);
}

#[stilra_unit::test]
fn button_scrolling_retires_the_grab_and_ends_the_scroll() {
    for reset in [false, true] {
        let mut fixture = Fixture::new();
        let config = Config::parse(
            "input mouse {\n scroll-method = on-button-down\n}\n",
            Mods::SUPER,
        )
        .unwrap();
        fixture.harness.state.seat.devices.configure(config.input);
        let id = fixture.harness.state.add_input_device("mouse", Spec::Mouse);
        let raw = |kind, code, value| Raw {
            kind,
            code,
            value,
            time_us: 8_000,
        };
        fixture.harness.state.device_records(
            id,
            &[
                raw(EV_KEY, BTN_MIDDLE, 1),
                raw(EV_REL, REL_Y, 5),
                raw(EV_SYN, SYN_REPORT, 0),
            ],
        );
        fixture.pump();
        assert_eq!(fixture.buttons(0), [(u32::from(BTN_MIDDLE), true)]);
        if reset {
            fixture.harness.state.reset_input();
        } else {
            fixture
                .harness
                .state
                .device_records(id, &[raw(EV_KEY, BTN_MIDDLE, 0)]);
        }
        fixture.pump();
        assert_eq!(fixture.buttons(0), [(u32::from(BTN_MIDDLE), false)]);
        assert_eq!(fixture.peer(0).probe.axis_stops, 2);
        assert_eq!(fixture.harness.state.seat.pointer_focus.buttons_held, 0);
    }
}
