//! A launcher that ignores an early WM_TAKE_FOCUS, then focuses a child.

use super::{BUTTON_LEFT, Control, Journey, click, point, serve_until, x_client, xwayland, xword};
use std::sync::mpsc::{Sender, channel};
use stilra_fakes::x11::X;

fn focus(x: &mut X, target: u32, timestamp: u32) {
    let mut body = target.to_le_bytes().to_vec();
    body.extend(timestamp.to_le_bytes());
    x.request(42, 0, &body).unwrap(); // SetInputFocus, RevertToNone
    x.sync().unwrap();
}

fn client(mut x: X, steps: Sender<&'static str>) {
    let (language, login, child) = (x.new_id(), x.new_id(), x.new_id());
    let hints = x.atom("WM_HINTS").unwrap();
    let protocols = x.atom("WM_PROTOCOLS").unwrap();
    let take = x.atom("WM_TAKE_FOCUS").unwrap();
    for (window, color) in [(language, 0x00_ff_00), (login, 0xff_00_00)] {
        x.create_window(window, x.root, (300, 200), 2 | (1 << 11), &[color, 1 << 21])
            .unwrap();
        x.set_class(window, "journey-launcher").unwrap();
    }
    x.create_window(child, login, (150, 100), 2 | (1 << 11), &[0xff_00_00, 3])
        .unwrap();
    x.map(language).unwrap();
    for window in [language, login] {
        while {
            let event = x.read32().unwrap();
            assert_ne!(event[0], 0);
            event[0] != 9 || xword(&event, 4) != window
        } {}
        if window == language {
            x.request(4, 0, &language.to_le_bytes()).unwrap(); // DestroyWindow
            x.map(child).unwrap();
            x.map(login).unwrap();
        }
    }

    // Only after passive FocusIn does the login advertise its true focus model.
    let mut input_hint = [0; 36];
    input_hint[0] = 1;
    x.property(login, hints, hints, 32, &input_hint).unwrap();
    x.property(login, protocols, 4, 32, &take.to_le_bytes())
        .unwrap();
    let mut offers = 0;
    let mut expected = [
        (2, 23),
        (3, 23),
        (2, 38),
        (3, 38),
        (2, 56),
        (3, 56),
        (2, 54),
        (3, 54),
    ]
    .into_iter();
    loop {
        let event = x.read32().unwrap();
        assert_ne!(event[0], 0, "X11 error {}", event[1]);
        match event[0] & 0x7f {
            33 if xword(&event, 4) == login
                && xword(&event, 8) == protocols
                && xword(&event, 12) == take =>
            {
                let timestamp = xword(&event, 16);
                assert_ne!(timestamp, 0);
                offers += 1;
                if offers == 1 {
                    // Wine can ignore this offer during a WM_STATE transition.
                    x.request(43, 0, &[]).unwrap();
                    assert_eq!(xword(&x.reply().unwrap(), 8), 0);
                    steps.send("ignored offer").unwrap();
                } else {
                    focus(&mut x, child, timestamp);
                }
            }
            code @ (2 | 3) => {
                assert_eq!(xword(&event, 12), child);
                assert_eq!(Some((code, event[1])), expected.next());
                if code == 3 {
                    match event[1] {
                        23 => steps.send("Tab").unwrap(),
                        38 => {
                            assert_eq!(offers, 2, "click preserved existing child focus");
                            focus(&mut x, 0, 0);
                            steps.send("lost child focus").unwrap();
                        }
                        56 => steps.send("recovered child focus").unwrap(),
                        54 => {
                            steps.send("returned to login").unwrap();
                            return;
                        }
                        _ => unreachable!(),
                    }
                }
            }
            _ => {}
        }
    }
}

pub(super) fn exercise(journey: &mut Journey) {
    let home = journey.home();
    let display = journey.listen_x11(&home);
    let (steps, received) = channel();
    x_client(&display, move |x| client(x, steps));
    let wait = |journey: &mut Journey, what| {
        serve_until(journey, what, |_| {
            received.try_recv().is_ok_and(|step| {
                assert_eq!(step, what);
                true
            })
        });
    };
    let aim = |journey: &mut Journey| {
        let [x, y, w, h] = xwayland::shows(journey, "login", [255, 0, 0]);
        point(journey, (x + w / 2, y + h / 2));
    };

    wait(journey, "ignored offer");
    aim(journey);
    click(journey, BUTTON_LEFT);
    journey.key("Tab");
    wait(journey, "Tab");
    click(journey, BUTTON_LEFT);
    journey.key("a");
    wait(journey, "lost child focus");
    click(journey, BUTTON_LEFT);
    journey.key("b");
    wait(journey, "recovered child focus");

    let native = journey.add_client();
    journey.client(native).listen_for_input();
    journey.client(native).create_window("native", 0x20_40_60);
    journey.until("native window focused", |j| {
        j.windows().iter().any(|w| Some(w.id) == j.focused())
    });
    journey.key("d");
    assert_eq!(
        journey.client(native).take_input(),
        [(32, true), (32, false)]
    );
    aim(journey);
    click(journey, BUTTON_LEFT);
    journey.key("c");
    wait(journey, "returned to login");
}
