use super::*;
use crate::{Mouse, ScrollMethod};

fn sequence(pad: &mut Touchpad, records: &[(u16, u16, i32)]) -> Vec<Event> {
    let mut events = Vec::new();
    for &(kind, code, value) in records {
        pad.event(
            Raw {
                kind,
                code,
                value,
                time_us: 100,
            },
            &mut |event| events.push(event),
        );
    }
    events
}

#[test]
fn first_frame_physical_click_cannot_also_tap() {
    let mut pad = Touchpad::new(Settings::default(), 1000, 10, 10);
    let events = sequence(
        &mut pad,
        &[
            (EV_ABS, ABS_MT_TRACKING_ID, 1),
            (EV_ABS, ABS_MT_POSITION_X, 500),
            (EV_KEY, BTN_LEFT, 1),
            (EV_SYN, SYN_REPORT, 0),
            (EV_KEY, BTN_LEFT, 0),
            (EV_ABS, ABS_MT_TRACKING_ID, -1),
            (EV_SYN, SYN_REPORT, 0),
        ],
    );
    assert_eq!(
        events,
        [
            Event::Button {
                code: BTN_LEFT,
                down: true
            },
            Event::Button {
                code: BTN_LEFT,
                down: false
            }
        ]
    );
}

#[test]
fn disabled_two_finger_swipe_cannot_turn_into_right_click() {
    let mut settings = Settings::default();
    settings.scroll.method = ScrollMethod::None;
    let mut pad = Touchpad::new(settings, 1000, 10, 10);
    let events = sequence(
        &mut pad,
        &[
            (EV_ABS, ABS_MT_TRACKING_ID, 1),
            (EV_ABS, ABS_MT_POSITION_X, 400),
            (EV_ABS, ABS_MT_SLOT, 1),
            (EV_ABS, ABS_MT_TRACKING_ID, 2),
            (EV_ABS, ABS_MT_POSITION_X, 600),
            (EV_SYN, SYN_REPORT, 0),
            (EV_ABS, ABS_MT_POSITION_X, 650),
            (EV_ABS, ABS_MT_SLOT, 0),
            (EV_ABS, ABS_MT_POSITION_X, 450),
            (EV_SYN, SYN_REPORT, 0),
            (EV_ABS, ABS_MT_TRACKING_ID, -1),
            (EV_ABS, ABS_MT_SLOT, 1),
            (EV_ABS, ABS_MT_TRACKING_ID, -1),
            (EV_SYN, SYN_REPORT, 0),
        ],
    );
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn shifted_pad_origin_applies_to_palms_and_button_areas() {
    for minimum in [-1000, 1000] {
        let settings = Settings {
            button_areas: true,
            ..Settings::default()
        };
        let mut pad = Touchpad::new(settings, 1000, 10, 10)
            .with_horizontal_minimum(minimum)
            .with_vertical_range(Some(crate::touchscreen::Range {
                minimum: 0,
                maximum: 500,
            }));
        sequence(
            &mut pad,
            &[
                (EV_ABS, ABS_MT_TRACKING_ID, 1),
                (EV_ABS, ABS_MT_POSITION_X, minimum + 700),
                (EV_ABS, ABS_MT_POSITION_Y, 490),
                (EV_SYN, SYN_REPORT, 0),
            ],
        );
        assert_eq!(pad.fingers, 1);
        assert_eq!(pad.area_button(), BTN_RIGHT);
        sequence(
            &mut pad,
            &[
                (EV_ABS, ABS_MT_TRACKING_ID, 2),
                (EV_ABS, ABS_MT_POSITION_X, minimum + 10),
                (EV_SYN, SYN_REPORT, 0),
            ],
        );
        assert_eq!(pad.fingers, 0);
    }
}

#[test]
fn reconfiguring_mouse_scroll_still_retires_the_held_press() {
    let mut settings = Settings::mouse();
    settings.scroll.method = ScrollMethod::OnButtonDown;
    let mut mouse = Mouse::new(settings);
    let mut events = Vec::new();
    for (kind, code, value) in [
        (EV_KEY, BTN_MIDDLE, 1),
        (EV_REL, REL_Y, 5),
        (EV_SYN, SYN_REPORT, 0),
        (EV_KEY, BTN_MIDDLE, 0),
        (EV_REL, REL_Y, 5),
        (EV_SYN, SYN_REPORT, 0),
    ] {
        if kind == EV_KEY && value == 0 {
            mouse.configure(Settings::mouse());
        }
        mouse.event(
            Raw {
                kind,
                code,
                value,
                time_us: 100,
            },
            &mut |e| events.push(e),
        );
    }
    assert_eq!(events.iter().filter(|e| **e == Event::ScrollEnd).count(), 1);
    assert!(matches!(events.last(), Some(Event::Motion { .. })));
}
