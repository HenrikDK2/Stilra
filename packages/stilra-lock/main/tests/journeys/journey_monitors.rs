//! The lock screen on two monitors, one of them plugged in while the session is locked.

use stilra_journey::lockgreet::{clock, commits};
use stilra_journey::{Frame, Journey, Meta, Options, Pixels, frame, lockgreet};

const LOCK_MONITORS: Meta = Meta {
    name: "lock_monitors",
    risk: "a monitor plugged in while locked shows the desktop, stays without a lock screen, \
           or the password can no longer be typed",
    doc: "docs/usage/monitors.md#unplug-and-return",
    paths: &[
        "packages/stilra-lock/main",
        "packages/stilra-wm/lifecycle/src/session_lock.rs",
        "packages/stilra-wm/main/src/output",
        "packages/stilra-wm/dispatch-base/src/output_cycle",
        "packages/stilra-wm/output/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/dispatch-base/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const LOCK_PRIMARY_MONITOR: Meta = Meta {
    name: "lock_primary_monitor",
    risk: "the clock and the password field show on another monitor than the primary one, on \
           several or, for a frame, on the wrong one; typed text is lost when they move; the \
           other monitors are drawn again for every key",
    doc: "docs/usage/monitors.md#primary-monitor",
    ..LOCK_MONITORS
};

const WIDTH: i32 = 800;
const SIZE: (i32, i32) = (WIDTH, 600);
const SECRET: u32 = 0xd0_30_a0;

/// The whole monitor in `column`.
fn monitor(column: i32) -> [i32; 4] {
    [column * WIDTH, 0, WIDTH, SIZE.1]
}

fn hidden(frame: &Frame) -> bool {
    frame.count([0, 0, frame.width as i32, SIZE.1], frame::rgb(SECRET), 2) == 0
}

/// One colour on the whole monitor: neither a lock screen nor a wallpaper.
fn plain(frame: &Frame, column: i32) -> bool {
    let color = frame.rgb((column * WIDTH) as usize, 0);
    frame.count(monitor(column), color, 0) == (WIDTH * SIZE.1) as usize
}

#[test]
fn lock_monitors() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    };
    stilra_journey::run(&LOCK_MONITORS, options, |journey: &mut Journey| {
        journey.key("Super+2");
        let client = journey.add_client();
        journey.client(client).create_window("secret", SECRET);
        let open = journey.until_frame("the desktop window on WM-2", |frame| {
            frame.count(monitor(1), frame::rgb(SECRET), 2) > 10_000
        });
        journey.ctl("output off WM-2").expect("unplug WM-2");

        let helper = lockgreet::lock_helper(&journey.home());
        let env = lockgreet::lock_env(&helper);
        let lock = lockgreet::launch(journey, env!("CARGO_BIN_EXE_stilra-lock"), &env);
        journey.until("the lock to draw", |journey| {
            lockgreet::printed(journey.app(lock), "drawn") > 0
        });

        journey.app(lock).pause();
        journey.ctl("output on WM-2").expect("plug WM-2 in");
        for step in 0..10 {
            let frame = journey.frame();
            assert_eq!(frame.width, 2 * WIDTH as usize);
            assert!(hidden(&frame) && plain(&frame, 1), "step {step}");
            journey.frames(1);
        }

        journey.app(lock).go_on();
        let locked = journey.until_frame("a lock screen on WM-2", |frame| !plain(frame, 1));
        assert!(hidden(&locked));
        journey.shot_frame("both-locked", &locked);

        journey.ctl("output off WM-1").expect("unplug WM-1");
        journey.until_frame("the lock screen on the monitor that is left", |frame| {
            frame.width == WIDTH as usize && hidden(frame) && !plain(frame, 0)
        });
        journey.ctl("output on WM-1").expect("plug WM-1 in");
        journey.until_frame("both monitors locked again", |frame| {
            frame.width == 2 * WIDTH as usize && !plain(frame, 0) && !plain(frame, 1)
        });
        journey.text("journey");
        journey.key("Return");
        assert!(journey.until_exit(lock), "the lock exits 0 once PAM grants");
        journey.until_frame("the same desktop after unlock", |frame| {
            frame.width == open.width
                && frame::max_difference(frame, &open, monitor(0)) <= 2
                && frame::max_difference(frame, &open, monitor(1)) <= 2
        });
    });
}

/// Pixels of the monitor in `column`.
fn picture(frame: &Frame, column: i32) -> Vec<[u8; 3]> {
    let left = (column * WIDTH) as usize;
    (0..SIZE.1 as usize)
        .flat_map(|y| (left..left + WIDTH as usize).map(move |x| (x, y)))
        .map(|(x, y)| frame.rgb(x, y))
        .collect()
}

#[test]
fn lock_primary_monitor() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    };
    stilra_journey::run(&LOCK_PRIMARY_MONITOR, options, |journey: &mut Journey| {
        let helper = lockgreet::lock_helper(&journey.home());
        let mut env = lockgreet::lock_env(&helper);
        // Keep the entire clock in the pixel comparison across real minute boundaries.
        env.push(("WM_TEST_LOCK_SECONDS", "1700000000".into()));
        let mut pictures = Vec::new();
        for in_use in ["1", "2"] {
            journey.key(&format!("Super+{in_use}"));
            let lock = lockgreet::launch(journey, env!("CARGO_BIN_EXE_stilra-lock"), &env);
            journey.until("the lock to draw", |journey| {
                assert!(
                    !clock(&journey.frame(), WIDTH),
                    "never on the other monitor"
                );
                lockgreet::printed(journey.app(lock), "drawn") > 0
            });
            let frame = journey.until_frame("the clock on the primary", |f| clock(f, 0));
            journey.frames(5);
            assert_eq!(frame, journey.frame(), "it rests");
            pictures.push([picture(&frame, 0), picture(&frame, 1)]);

            if in_use == "1" {
                journey.text("journey");
                journey.key("Return");
                assert!(journey.until_exit(lock), "the lock exits 0 once PAM grants");
            }
        }
        assert!(pictures[0] == pictures[1], "whichever monitor was in use");
        let [_, backdrop] = &pictures[0];
        // The second lock still holds. Both monitors have the same wallpaper.
        let lock = 1;

        journey.step("keys and clicks");
        let drawn = commits(&journey.app(lock).log(), "WM-2");
        journey.pointer_to(WIDTH + 400, 325);
        journey.click(WIDTH + 400, 325);
        journey.text("jour");
        let typed = journey.until_frame("four dots on the primary", |frame| {
            let dots = [300, 320, 60, 12];
            frame
                .pixels(dots)
                .filter(|(_, _, rgb)| rgb[0] > 150)
                .count()
                > 40
        });
        assert!(picture(&typed, 1) == *backdrop, "nothing changes there");
        assert_eq!(commits(&journey.app(lock).log(), "WM-2"), drawn);
        journey.shot_frame("typed", &typed);

        journey.step("another primary");
        let content = picture(&typed, 0);
        let moved = |frame: &Frame| {
            assert!(!(clock(frame, 0) && clock(frame, WIDTH)), "never on both");
            picture(frame, 1) == content && picture(frame, 0) == *backdrop
        };
        journey.ctl("output primary WM-2").expect("a new primary");
        journey.until_frame("the content with its typed text on WM-2", moved);
        journey.ctl("output primary WM-1").expect("switch back");
        journey.until_frame("the typed text back on WM-1", |frame| {
            assert!(!(clock(frame, 0) && clock(frame, WIDTH)), "never on both");
            picture(frame, 0) == content && picture(frame, 1) == *backdrop
        });
        journey.ctl("output primary WM-2").expect("switch again");
        journey.until_frame("the typed text back on WM-2", moved);
        journey.ctl("output off WM-2").expect("unplugged");
        journey.until_frame("the content on the monitor that is left", |frame| {
            frame.width == WIDTH as usize && picture(frame, 0) == content
        });
        journey.ctl("output on WM-2").expect("plugged in again");
        journey.until_frame("the content back on WM-2", |frame| {
            frame.width == 2 * WIDTH as usize && moved(frame)
        });
        journey.text("ney");
        journey.key("Return");
        assert!(journey.until_exit(lock), "the whole password was typed");
    });
}

stilra_journey::catalog!(LOCK_MONITORS, LOCK_PRIMARY_MONITOR);
