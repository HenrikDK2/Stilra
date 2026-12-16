//! The lock screen's own motion over an opaque cover: the content rises and fades in, a wrong
//! password shakes the field, the right one fades the content out, and nothing draws at rest.
use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, frame, lockgreet};

const LOCK_MOTION: Meta = Meta {
    name: "lock_motion",
    risk: "The lock content pops in, shakes at rest, keeps drawing after it settles, ignores \
           reduced motion or reveals nothing but the backdrop after a wrong password",
    doc: "docs/usage/session.md#session-lock",
    paths: &[
        "packages/lock-screen/lock/src",
        "libs/facade/lock-screen/src",
        "libs/toolkit/ui/src/widgets/sign_in",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

/// The card (avatar, name, field) at 640x552.
const CARD: [i32; 4] = [207, 183, 225, 186];

/// Pixels of `area` that differ from its own backdrop (sampled at its corner).
fn ink(frame: &Frame, area: [i32; 4]) -> usize {
    let corner = frame.rgb((area[0] + 2) as usize, (area[1] + 2) as usize);
    let total = (area[2] * area[3]) as usize;

    total - frame.count(area, corner, 14)
}

fn commits(journey: &mut Journey, lock: usize) -> usize {
    journey
        .app(lock)
        .log()
        .lines()
        .filter(|line| line.contains("wl_surface@") && line.contains(".commit()"))
        .count()
}

fn launch(journey: &mut Journey, helper: &std::path::Path) -> usize {
    let config = journey.root().join("config/stilra");
    std::fs::create_dir_all(&config).expect("config directory");
    std::fs::write(
        config.join("config"),
        "wallpaper {\n mode = solid\n color = #346fcb\n}\n",
    )
    .expect("blue wallpaper");
    journey.freeze_apps(true);
    // Apps skip their motion in journeys unless told otherwise.
    let mut env = lockgreet::lock_env(helper);
    env.push(("WM_TEST_ANIMATIONS", "on".into()));
    let lock = lockgreet::launch(journey, env!("CARGO_BIN_EXE_lock"), &env);
    journey.until("lock drawn", |j| {
        lockgreet::printed(j.app(lock), "drawn") > 0
    });

    lock
}

/// The password field, where the shake shows.
const FIELD: [i32; 4] = [215, 283, 210, 34];

#[test]
fn lock_motion() {
    let options = Options {
        size: (640, 552),
        animations: true,
        ..Options::default()
    };
    stilra_journey::run(&LOCK_MOTION, options, |journey| {
        let helper = lockgreet::lock_helper(&journey.home());
        let lock = launch(journey, &helper);

        // Entrance: content grows in over the cover, then settles.
        let first = journey.frame();
        journey.shot("enter-start");
        let middle = {
            journey.frames(14);
            journey.frame()
        };
        journey.shot("enter-middle");
        journey.freeze_apps(false);
        journey.advance(std::time::Duration::from_secs(2));
        let settled = journey.frame();
        journey.shot("settled");
        assert!(
            ink(&first, CARD) * 2 < ink(&settled, CARD),
            "the card starts mostly hidden"
        );
        assert!(
            ink(&first, CARD) < ink(&middle, CARD) && ink(&middle, CARD) < ink(&settled, CARD),
            "the card grows in"
        );

        // No drawing at rest.
        let before = commits(journey, lock);
        journey.advance(std::time::Duration::from_secs(2));
        // At most the clock's minute tick.
        assert!(
            commits(journey, lock) <= before + 1,
            "a settled lock is idle"
        );

        // A wrong password shakes the field, then it rests where it began.
        journey.text("bad");
        journey.key("Return");
        journey.until("the denial", |journey| {
            lockgreet::printed(journey.app(lock), "denied") > 0
        });
        let swinging: Vec<Frame> = (0..40)
            .map(|_| {
                journey.frames(1);
                journey.frame()
            })
            .collect();
        journey.shot("shake");
        journey.advance(std::time::Duration::from_secs(1));
        let rested = journey.frame();
        assert!(
            swinging
                .iter()
                .any(|frame| frame::max_difference(frame, &rested, FIELD) > 30),
            "the field swings away from where it rests"
        );
        let before = commits(journey, lock);
        journey.advance(std::time::Duration::from_secs(2));
        assert!(
            commits(journey, lock) <= before + 1,
            "the shake stops drawing"
        );

        // The right password fades the content out before the lock ends.
        journey.text("journey");
        journey.freeze_apps(true);
        journey.key("Return");
        let full = ink(&settled, CARD);
        journey.until("the content to fade out under the lock", |journey| {
            journey.frames(1);
            let now = ink(&journey.frame(), CARD);
            now * 5 < full * 4
        });
        journey.shot("leaving");
        journey.freeze_apps(false);
        assert!(journey.until_exit(lock));
    });
}

stilra_journey::catalog!(LOCK_MOTION);
