use super::*;
#[test]
fn mouse_drop_retires_held_button_and_clears_pending_rel() {
    let mut devices = Devices::default();
    let id = devices.add("mouse", Spec::Mouse);
    let mut events = vec![];
    for (kind, code, value) in [
        (EV_KEY, BTN_LEFT, 1),
        (EV_SYN, SYN_REPORT, 0),
        (EV_REL, REL_X, 9),
        (EV_SYN, SYN_DROPPED, 0),
        (EV_REL, REL_X, 7),
        (EV_SYN, SYN_REPORT, 0),
    ] {
        devices.feed(
            id,
            Raw {
                kind,
                code,
                value,
                time_us: 100,
            },
            &mut |event, _| events.push(event),
        );
    }
    assert_eq!(
        (events, devices.remove(id)),
        (
            vec![
                Event::Button {
                    code: BTN_LEFT,
                    down: true
                },
                Event::Button {
                    code: BTN_LEFT,
                    down: false
                }
            ],
            vec![]
        )
    );
}
#[test]
fn pad_drop_retires_pad_button() {
    let mut devices = Devices::default();
    let id = devices.add(
        "pad",
        Spec::TabletPad(PadAxes {
            buttons: 1,
            axes: [None; 4],
        }),
    );
    let mut events = vec![];
    for (kind, code, value) in [
        (EV_KEY, stilra_input::tablet::PAD_BUTTON_FIRST, 1),
        (EV_SYN, SYN_REPORT, 0),
        (EV_SYN, SYN_DROPPED, 0),
        (EV_SYN, SYN_REPORT, 0),
    ] {
        devices.feed(
            id,
            Raw {
                kind,
                code,
                value,
                time_us: 100,
            },
            &mut |event, _| events.push(event),
        );
    }
    assert_eq!(
        events,
        vec![
            Event::TabletPadButton {
                button: 0,
                down: true
            },
            Event::TabletPadButton {
                button: 0,
                down: false
            }
        ]
    );
}

#[test]
fn dropped_release_is_not_replayed_after_resync() {
    let mut devices = Devices::default();
    let id = devices.add("mouse", Spec::Mouse);
    let mut events = vec![];
    for (kind, code, value) in [
        (EV_KEY, BTN_LEFT, 1),
        (EV_SYN, SYN_DROPPED, 0),
        (EV_KEY, BTN_RIGHT, 1),
        (EV_SYN, SYN_REPORT, 0),
        (EV_KEY, BTN_LEFT, 0),
        (EV_REL, REL_X, 3),
        (EV_SYN, SYN_REPORT, 0),
    ] {
        devices.feed(
            id,
            Raw {
                kind,
                code,
                value,
                time_us: 100,
            },
            &mut |event, _| events.push(event),
        );
    }
    assert!(matches!(
        events.as_slice(),
        [
            Event::Button {
                code: BTN_LEFT,
                down: true
            },
            Event::Button {
                code: BTN_LEFT,
                down: false
            },
            Event::Motion {
                unaccelerated: (3.0, 0.0),
                ..
            }
        ]
    ));
}
