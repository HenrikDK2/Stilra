//! The lock screen on two monitors, one of them plugged in while the session is locked.

use stilra_journey::{Frame, Journey, Meta, Options, Pixels, frame, lockgreet};

const LOCK_MONITORS: Meta = Meta {
    name: "lock_monitors",
    risk: "a monitor plugged in while locked shows the desktop, stays without a lock screen, \
           or the password can no longer be typed",
    doc: "docs/usage/monitors.md#unplug-and-return",
    paths: &[
        "packages/stilra-lock/main",
        "packages/stilra-wm/main/src/handlers/session/session_lock.rs",
        "packages/stilra-wm/main/src/output",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const LOCK_FOCUSED_MONITOR: Meta = Meta {
    name: "lock_focused_monitor",
    risk: "the text cursor waits on another monitor than the one that was in use",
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

/// The password field and its ring on the monitor in `column`.
fn field(frame: &Frame, column: i32) -> Vec<[u8; 3]> {
    let left = column * WIDTH;
    let pixels = (300..370).flat_map(|y| (240..560).map(move |x| (left + x, y)));
    pixels
        .map(|(x, y)| frame.rgb(x as usize, y as usize))
        .collect()
}

#[test]
fn lock_focused_monitor() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    };
    stilra_journey::run(&LOCK_FOCUSED_MONITOR, options, |journey: &mut Journey| {
        let helper = lockgreet::lock_helper(&journey.home());
        let env = lockgreet::lock_env(&helper);
        let mut fields = Vec::new();
        for monitor in ["1", "2"] {
            journey.key(&format!("Super+{monitor}"));
            let lock = lockgreet::launch(journey, env!("CARGO_BIN_EXE_stilra-lock"), &env);
            journey.until("the lock to draw", |journey| {
                lockgreet::printed(journey.app(lock), "drawn") > 0
            });
            let frame = journey.until_frame("one focused field", |frame| {
                field(frame, 0) != field(frame, 1)
            });
            fields.push([field(&frame, 0), field(&frame, 1)]);
            journey.text("journey");
            journey.key("Return");
            assert!(journey.until_exit(lock), "the lock exits 0 once PAM grants");
        }
        fields[1].reverse();
        assert!(fields[0] == fields[1], "the focused field changes monitor");
    });
}

stilra_journey::catalog!(LOCK_MONITORS, LOCK_FOCUSED_MONITOR);
