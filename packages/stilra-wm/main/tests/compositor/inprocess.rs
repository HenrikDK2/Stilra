//! In-process compositor cases (tier 1): compositor and clients in this process, driven
//! through `stilra_journey::testing::Control`. Run under nextest, one process per case (the fixture
//! re-executes the case once to install its virtual clock page).

use std::time::Duration;
use stilra_journey::testing::{Control, Fixture, Options};

const FRAME: Duration = Duration::from_millis(9);
const BLUE: u32 = 0x20_60_c0;
const BLUE_RGB: [u8; 3] = [0x20, 0x60, 0xc0];

fn center([x, y, w, h]: [i32; 4]) -> (usize, usize) {
    ((x + w / 2) as usize, (y + h / 2) as usize)
}

/// Protects docs/usage/display.md animations: an opening window zooms and fades in over the
/// configured duration; mid-way it is drawn smaller and translucent, after it is drawn
/// at its tile, opaque, and the frame is final.
#[test]
fn opening_animation_has_intermediate_and_final_frame() {
    let mut wm = Fixture::with_options(Options {
        config: "animations {\n enabled = yes\n open = linear 200ms\n}\n".into(),
        ..Options::default()
    });
    let client = wm.add_client();
    wm.client(client).create_window("opening", BLUE);
    wm.advance(FRAME);
    let opened = wm.window("opening");
    assert!(
        wm.animation().tracks.contains(&(opened.id, "open")),
        "opening starts the open animation: {:?}",
        wm.animation()
    );

    wm.advance(Duration::from_millis(100));
    let mid = wm.window("opening");
    let [x, y, w, h] = mid.rect.expect("laid out");
    let [dx, dy, dw, dh] = mid.drawn.expect("drawn");
    assert!(
        dw < w && dh < h && dx > x && dy > y,
        "mid-way the window is drawn inside its tile: {mid:?}"
    );
    assert!(
        (10..90).contains(&mid.opacity),
        "mid-way it is translucent: {mid:?}"
    );
    let state = wm.animation();
    assert!(
        state.running && !state.settled,
        "still animating: {state:?}"
    );
    let probe = center(mid.content.expect("laid out"));
    let blended = wm.frame().rgb(probe.0, probe.1);
    assert_ne!(blended, BLUE_RGB, "mid-way frame blends the window in");

    wm.advance(Duration::from_millis(120));
    let done = wm.window("opening");
    assert_eq!(
        done.drawn, done.rect,
        "drawn at its tile after the animation"
    );
    assert_eq!(done.opacity, 100, "opaque after the animation");
    let state = wm.animation();
    assert!(state.settled, "animation over, frame final: {state:?}");
    assert_eq!(
        wm.frame().rgb(probe.0, probe.1),
        BLUE_RGB,
        "final frame shows the window"
    );
}

/// Zero configured gaps leave no wallpaper around or between opaque handle-mode tiles.
#[test]
fn gapless_handle_tiles_fill_the_output() {
    let mut wm = Fixture::with_options(Options {
        size: (640, 400),
        config: "gaps {\n inner = 0\n outer = 0\n}\nfocus-indicator-style = handle\nfocus-indicator = off\n".into(),
        ..Options::default()
    });
    let client = wm.add_client();
    for app in ["first", "second", "third"] {
        wm.client(client).create_window(app, BLUE);
        wm.advance(FRAME);
        // Past the open animation: the third window is still fading in (85%) at 100 ms.
        wm.advance(Duration::from_millis(500));
    }

    for app in ["first", "second", "third"] {
        let window = wm.window(app);
        assert_eq!(window.content, window.rect, "{app}: no reserved border");
    }

    let shot = wm.frame();
    for (x, y) in [
        (0, 0),
        (639, 0),
        (0, 399),
        (639, 399),
        (319, 100),
        (320, 100),
        (480, 199),
        (480, 200),
        (100, 0),
        (100, 399),
    ] {
        assert_eq!(shot.rgb(x, y), BLUE_RGB, "wallpaper seam at {x},{y}");
    }
}

fn focus_pair(style: &str, motion: &str) -> Fixture {
    let mut wm = Fixture::with_options(Options {
        size: (640, 400),
        config: format!(
            "focus-indicator = always\nfocus-indicator-style = {style}\n\
             theme {{\n outline-active = #ff0000\n outline-inactive = #000000\n}}\n\
             animations {{\n enabled = yes\n {motion}\n}}\n"
        ),
        ..Options::default()
    });
    let client = wm.add_client();
    for app in ["first", "second"] {
        wm.client(client).create_window(app, BLUE);
        wm.advance(FRAME);
        wm.advance(Duration::from_millis(500));
    }
    wm
}

fn focus_tile(wm: &mut Fixture, app: &str) {
    let window = wm.window(app);
    let (x, y) = center(window.rect.expect("tile"));
    let previous = wm.focused().expect("previously focused tile");
    assert_ne!(previous, window.id);
    wm.input(stilra_journey::testing::Input::PointerTo {
        x: x as f64,
        y: y as f64,
    });
    assert_eq!(wm.focused(), Some(previous));
    // Exercise the real dwell timer. Motion within the same tile must not
    // restart the wait or delay the first focused frame past 28 ms.
    wm.advance(Duration::from_millis(27));
    assert_eq!(wm.focused(), Some(previous));
    wm.input(stilra_journey::testing::Input::PointerTo {
        x: (x + 1) as f64,
        y: y as f64,
    });
    wm.advance(Duration::from_millis(1));
    assert_eq!(wm.focused(), Some(window.id));
}

fn mark(wm: &mut Fixture, app: &str) -> u8 {
    let [x, y, w, _] = wm.window(app).rect.expect("tile");
    wm.frame().rgb((x + w / 2) as usize, y as usize)[0]
}

#[test]
fn focus_handle_is_visible_on_first_draw_and_reverses() {
    let mut wm = focus_pair("handle", "");
    let base = mark(&mut wm, "first");
    focus_tile(&mut wm, "first");
    let first = mark(&mut wm, "first");
    let previous = mark(&mut wm, "second");
    wm.advance(Duration::from_millis(45));
    let mid = mark(&mut wm, "first");
    focus_tile(&mut wm, "second");
    let reversed = mark(&mut wm, "first");
    wm.advance(Duration::from_millis(150));
    assert!(first > previous && first < mid && mid < 255);
    assert!(base < reversed && reversed < mid);
    assert_eq!(mark(&mut wm, "first"), base);
    assert!(wm.animation().settled);
}

#[test]
fn focus_outline_uses_configured_curve_and_speed() {
    let mut wm = focus_pair("outline", "focus = linear 200ms\n speed = 2");
    focus_tile(&mut wm, "first");
    let first = mark(&mut wm, "first");
    wm.advance(Duration::from_millis(50));
    let mid = mark(&mut wm, "first");
    wm.advance(Duration::from_millis(50));
    assert!((148..=152).contains(&first), "first draw: {first}");
    assert!((205..=209).contains(&mid), "halfway: {mid}");
    assert_eq!(mark(&mut wm, "first"), 255);
    assert!(wm.animation().settled);
}

#[test]
fn disabled_focus_motion_transfers_immediately() {
    let mut wm = focus_pair("outline", "focus = linear 0ms");
    focus_tile(&mut wm, "first");
    assert_eq!(mark(&mut wm, "first"), 255);
    assert_eq!(mark(&mut wm, "second"), 0);
    assert!(wm.animation().settled);
}

#[test]
fn directional_focus_and_move_follow_stacked_outputs() {
    use stilra_journey::KEY_LEFTMETA;
    use stilra_journey::testing::Input;
    const SHIFT: u32 = 42;
    const UP: u32 = 103;
    const DOWN: u32 = 108;
    const T: u32 = 20;

    let mut wm = Fixture::with_options(Options {
        size: (640, 400),
        outputs: 2,
        // No gaps: the restored floating position is the output origin plus the saved offset.
        config: "gaps {\n inner = 0\n outer = 0\n}\noutput WM-2 {\n position = 0,400\n}\nanimations {\n enabled = no\n}\n".into(),
        ..Options::default()
    });
    let chord = |wm: &mut Fixture, keys: &[u32]| {
        for &code in keys {
            wm.input(Input::Key { code, down: true });
        }
        for &code in keys.iter().rev() {
            wm.input(Input::Key { code, down: false });
        }
        wm.advance(FRAME);
    };
    let client = wm.add_client();
    wm.client(client).create_window("top", BLUE);
    wm.advance(FRAME);
    let top = wm.window("top").id;
    assert_eq!(wm.focused(), Some(top));

    chord(&mut wm, &[KEY_LEFTMETA, DOWN]);
    assert_eq!(wm.workspace(), 1);
    wm.client(client).create_window("bottom", 0x80_30_20);
    wm.advance(FRAME);
    let [dest_x, dest_y, ..] = wm.window("bottom").rect.unwrap();
    chord(&mut wm, &[KEY_LEFTMETA, UP]);
    assert_eq!(wm.focused(), Some(top));

    // Tile a floating window, move it and restore its previous position.
    chord(&mut wm, &[KEY_LEFTMETA, T]);
    let [left, top_y, width, height] = wm.window("top").content.unwrap();
    chord(&mut wm, &[KEY_LEFTMETA, T]);
    chord(&mut wm, &[KEY_LEFTMETA, SHIFT, DOWN]);
    let moved = wm.window("top");
    assert_eq!(moved.workspace, Some(1));
    assert_eq!(wm.focused(), Some(top));
    let (x, y) = center(moved.content.unwrap());
    assert_eq!(wm.frame().rgb(x, y), BLUE_RGB);

    chord(&mut wm, &[KEY_LEFTMETA, T]);
    let restored = wm.window("top").content.unwrap();
    assert_eq!(restored, [dest_x + left, dest_y + top_y, width, height]);
    let (x, y) = center(restored);
    assert_eq!(wm.frame().rgb(x, y), BLUE_RGB);
}

/// Clients waiting for xdg_toplevel configure must get an answer even if an
/// app rule refuses unmaximize, or they request their current state again.
#[test]
fn maximize_requests_always_receive_the_effective_state() {
    let mut wm = Fixture::with_options(Options {
        config: "app explicit-tile {\n floating = no\n}\n".into(),
        ..Options::default()
    });
    let client = wm.add_client();
    for app in ["explicit-tile", "ordinary"] {
        let id = wm.client(client).create_window(app, BLUE);
        wm.advance(FRAME);
        for maximize in [true, false, false, true, true] {
            let window = wm.client(client).window(id);
            let before = window.configures;
            if maximize {
                window.toplevel.set_maximized();
            } else {
                window.toplevel.unset_maximized();
            }
            wm.advance(FRAME);
            let window = wm.client(client).window(id);
            assert!(window.configures > before, "{app} maximize={maximize}");
            assert_eq!(window.maximized, maximize || app == "explicit-tile");
        }
    }
}

/// Hiding a window must not tell the client to switch to a maximized layout.
#[test]
fn hidden_windows_keep_their_maximized_state() {
    let mut wm = Fixture::new();
    let client = wm.add_client();
    let id = wm.client(client).create_window("hidden", BLUE);
    wm.advance(FRAME);
    for maximized in [true, false] {
        let window = wm.client(client).window(id);
        if !maximized {
            window.toplevel.unset_maximized();
            wm.advance(FRAME);
        }
        let rect = wm.window("hidden").rect;
        wm.chord(&[125], 3);
        wm.advance(FRAME);
        assert!(wm.window("hidden").rect.is_none());
        assert_eq!(wm.client(client).window(id).maximized, maximized);
        wm.chord(&[125], 2);
        wm.advance(FRAME);
        wm.client(client).window(id).toplevel.set_minimized();
        wm.advance(FRAME);
        assert!(wm.window("hidden").rect.is_none());
        assert_eq!(wm.client(client).window(id).maximized, maximized);
        wm.chord(&[56], 15);
        wm.advance(FRAME);
        assert_eq!(wm.window("hidden").rect, rect);
    }
}
