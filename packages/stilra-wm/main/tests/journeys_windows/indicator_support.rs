//! Shared steps and pixel probes of the cases in `journey_windows_indicator.rs`.

use stilra_journey::{Control, Journey, Options, Pixels, frame};

pub(super) const MARK: u32 = 0xfd13b7;
pub(super) const BASE: &str =
    "theme {\n outline-active = #fd13b7\n}\nfocus-indicator-style = outline\n";

pub(super) fn options(mode: &str) -> Options {
    Options {
        config: format!("{BASE}focus-indicator = {mode}\n"),
        ..Options::default()
    }
}

/// App ids of the windows on screen whose top border edge shows the mark.
pub(super) fn marked(journey: &mut Journey) -> Vec<String> {
    let shot = journey.frame();
    let mut found = Vec::new();

    for window in journey.windows() {
        let Some([x, y, w, _]) = window.rect else {
            continue;
        };

        if shot.count([x, y, w, 2], frame::rgb(MARK), 0) * 2 >= w as usize {
            found.push(window.app_id.unwrap_or_default());
        }
    }

    found
}

pub(super) fn appears(journey: &mut Journey, what: &str) -> String {
    let mut shown = Vec::new();
    journey.until(what, |journey| {
        shown = marked(journey);
        !shown.is_empty()
    });
    assert_eq!(
        shown.len(),
        1,
        "{what}: one window shows the mark, not {shown:?}"
    );

    shown.remove(0)
}

/// Samples every 100 ms of virtual time, for at most 4 s: a frame readback costs more
/// than the frames between samples.
pub(super) fn fades(journey: &mut Journey, what: &str) {
    for _ in 0..40 {
        if marked(journey).is_empty() {
            return;
        }

        journey.frames(6);
    }

    panic!("waiting for {what}: still shows the indicator after 4 s");
}

pub(super) fn stays_hidden(journey: &mut Journey, what: &str) {
    for _ in 0..20 {
        journey.frames(12);
        let shown = marked(journey);
        assert!(shown.is_empty(), "{what}: {shown:?} shows the indicator");
    }
}

pub(super) fn open(journey: &mut Journey, client: stilra_journey::testing::ClientId, app_id: &str) {
    let count = journey.windows().len();
    journey.client(client).create_window(app_id, 0x30_40_50);
    journey.until(&format!("{app_id} to map"), |journey| {
        journey.windows().len() > count && journey.window(app_id).rect.is_some()
    });
}

pub(super) fn center(journey: &Journey, app_id: &str) -> (i32, i32) {
    let [x, y, w, h] = journey.window(app_id).rect.expect("laid out");

    (x + w / 2, y + h / 2)
}
