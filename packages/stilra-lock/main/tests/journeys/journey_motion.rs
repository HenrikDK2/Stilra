//! The lock screen's own motion over an opaque cover: the content rises and fades in, a wrong
//! password shakes the field, the right one fades the content out, and nothing draws at rest.
use stilra_journey::frame::ink;
use stilra_journey::{Control, Frame, Journey, Meta, Options, frame, lockgreet};

const LOCK_MOTION: Meta = Meta {
    name: "lock_motion",
    risk: "The lock content pops in, shakes at rest, keeps drawing after it settles, ignores \
           reduced motion or reveals nothing but the backdrop after a wrong password",
    doc: "docs/usage/session.md#session-lock",
    paths: &[
        "packages/stilra-lock/main/src",
        "libs/facade/lock-screen/src",
        "libs/toolkit/ui/dialogs/src/widgets/sign_in",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

/// The card (avatar, name, field) at 640x552.
const CARD: [i32; 4] = [207, 183, 225, 186];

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
    let lock = lockgreet::launch(journey, env!("CARGO_BIN_EXE_stilra-lock"), &env);
    journey.until("lock drawn", |j| {
        lockgreet::printed(j.app(lock), "drawn") > 0
    });

    lock
}

const MOTION: &str = "samples mid-animation by design";

/// Steps the frozen clock `count` frames, then samples once the lock has drawn that time:
/// it repaints without pause mid-animation, so the second commit after the step has it.
fn stepped(journey: &mut Journey, lock: usize, count: u32) -> Frame {
    journey.frames_unsettled(MOTION, count);
    let before = commits(journey, lock);
    journey.until("the lock to draw the stepped time", |journey| {
        commits(journey, lock) >= before + 2
    });
    journey.frame_unsettled(MOTION)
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
        let first = journey.frame_unsettled(MOTION);
        journey.shot_frame("enter-start", &first);
        let middle = stepped(journey, lock, 14);
        journey.shot_frame("enter-middle", &middle);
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
                journey.frames_unsettled(MOTION, 1);
                journey.frame_unsettled(MOTION)
            })
            .collect();
        let shake = journey.frame_unsettled(MOTION);
        journey.shot_frame("shake", &shake);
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
            journey.frames_unsettled(MOTION, 1);
            let now = ink(&journey.frame_unsettled(MOTION), CARD);
            now * 5 < full * 4
        });
        let leaving = journey.frame_unsettled(MOTION);
        journey.shot_frame("leaving", &leaving);
        journey.freeze_apps(false);
        assert!(journey.until_exit(lock));
    });
}

stilra_journey::catalog!(LOCK_MOTION);
