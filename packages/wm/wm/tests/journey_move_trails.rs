//! Super+drag a focused floating window: no frame keeps a trail of old border edges.

use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, KEY_LEFTMETA, Meta, Options, Pixels, frame,
};

const MOVE_TRAILS: Meta = Meta {
    name: "move_trails",
    risk: "a moved window leaves stale copies of its focus outline (trails) because the \
           compositor does not repaint the area it vacated",
    doc: "docs/behavior/behavior-windowing.md#focus-indicator",
    paths: &["packages/wm/wm/src", "packages/wm/wm-core/src"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/window_move_trails.py scene (case window-move-trails, SDR \
               outline drag; foot replaced by an in-process test client)",
};

/// The outline in the active colour marks focus; `always` keeps it shown from the
/// start, so the baseline needs no modifier timing.
const CONFIG: &str = "focus-indicator = always\nfocus-indicator-style = outline\n\
                      theme {\n outline-active = #fd13b7\n}\n";
const OUTLINE: u32 = 0xfd13b7;
const CLIENT: u32 = 0x30_40_50;
/// A border stroke is a run of at least this many outline pixels in one row.
const LONG: usize = 24;

/// `(dx, dy)` per move: down, up, diagonal, each slow then fast (window_move_trails.py).
fn steps() -> Vec<(i32, i32)> {
    let mut steps = vec![(0, 6); 8];
    steps.extend([(0, -6); 8]);
    steps.extend([(5, 5); 8]);
    steps.extend([(0, 40); 4]);
    steps.extend([(0, -40); 4]);
    steps.extend([(60, 40); 3]);

    steps
}

/// Bands of adjacent rows that hold an outline stroke.
fn bands(frame: &Frame) -> Vec<[i32; 2]> {
    let full = [0, 0, frame.width as i32, frame.height as i32];
    frame::bands(&frame.rows_with_run(full, frame::rgb(OUTLINE), 0, LONG))
}

#[test]
fn move_trails() {
    let options = Options {
        config: CONFIG.into(),
        ..Options::default()
    };

    stilra_journey::run(&MOVE_TRAILS, options, |journey: &mut Journey| {
        let client = journey.add_client();
        journey.client(client).create_window("trails", CLIENT);
        journey.until("the window to map", |journey| !journey.windows().is_empty());
        journey.key("Super+t");
        journey.until("Super+T to float the window", |journey| {
            journey.window("trails").floating
        });
        journey.frames(2);

        let expected = bands(&journey.frame()).len();
        assert!(
            expected >= 2,
            "the focus outline is not visible before the drag"
        );

        let [left, top, width, height] = journey.window("trails").rect.expect("laid out");
        let (mut x, mut y) = (left + width / 2, top + height / 2);
        journey.send_key(KEY_LEFTMETA, true);
        journey.input(Input::PointerTo {
            x: f64::from(x),
            y: f64::from(y),
        });
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: true,
        });
        let mut stale = Vec::new();

        for (dx, dy) in steps() {
            (x, y) = (x + dx, y + dy);
            journey.input(Input::PointerTo {
                x: f64::from(x),
                y: f64::from(y),
            });
            journey.frames(1);
            let found = bands(&journey.frame());

            if found.len() > expected {
                stale.push(found);
            }
        }

        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: false,
        });
        journey.send_key(KEY_LEFTMETA, false);
        journey.frames(2);
        let moved = journey.window("trails").rect.expect("laid out");
        let delta = steps()
            .iter()
            .fold([0, 0], |[x, y], (dx, dy)| [x + dx, y + dy]);
        assert_eq!(
            [moved[0] - left, moved[1] - top],
            delta,
            "the window followed the pointer"
        );
        assert!(
            stale.is_empty(),
            "frames kept stale outline bands: {:?}",
            &stale[..stale.len().min(3)]
        );
    });
}

stilra_journey::catalog!(MOVE_TRAILS);
