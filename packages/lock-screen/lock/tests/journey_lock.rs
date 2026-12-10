//! The lock screen against the in-process compositor: password and pointer handling,
//! PAM account checks on the fingerprint path, and a crashed lock client failing closed.
//!
//! The lock is started directly (as `lock_policy.py` starts its takeover clients); the
//! compositor-started paths (Super+L, idle lock) and device loss are the tier-2 case
//! `lock_idle` in `libs/support/journey-boot`. A test client window stands for the
//! private desktop the lock must hide.

use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, frame, lockgreet,
};

const LOCK_PASSWORD: Meta = Meta {
    name: "lock_password",
    risk: "The lock leaves desktop content visible, draws no mask per typed character, \
           drops the text cursor during a selection drag that leaves the field, or exits \
           on the right password without unlocking",
    doc: "docs/behavior/behavior-session.md#session-lock",
    paths: &[
        "packages/lock-screen/lock",
        "libs/facade/app/src/lock_screen.rs",
        "libs/facade/app/src/lock_views.rs",
        "packages/wm/wm/src/handlers/session/session_lock.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/shell_cases.py lock (steps 'show a masked character on the \
               fractional-scale lock screen', 'keep the password selection cursor until \
               release outside the field', password unlock)",
};

const LOCK_FINGERPRINT: Meta = Meta {
    name: "lock_fingerprint",
    risk: "An empty-field (fingerprint) unlock skips PAM account management, so a \
           restricted account unlocks, or an approved fingerprint does not unlock",
    doc: "docs/behavior/behavior-session.md#session-lock",
    paths: &["packages/lock-screen/lock/src/auth.rs"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/lock_policy.py check_fingerprint (case lock)",
};

const LOCK_TAKEOVER: Meta = Meta {
    name: "lock_takeover",
    risk: "A lock client killed during authentication unlocks the session or leaves its \
           PAM helper running, or a replacement lock cannot take over and unlock",
    doc: "docs/behavior/behavior-session.md#session-lock",
    paths: &[
        "packages/wm/wm/src/handlers/session/session_lock.rs",
        "packages/lock-screen/lock/src/auth.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/lock_policy.py helper_lifetime (case lock)",
};

const LOCK: &str = env!("CARGO_BIN_EXE_lock");
/// The password field at the default 1280x800 output, scale 1.
const FIELD: [i32; 4] = [497, 416, 285, 39];
/// Inside the field, clear of its border: where masks appear.
const ANSWER: [i32; 4] = [500, 418, 280, 35];
const WHOLE: [i32; 4] = [0, 0, 1280, 800];
/// The desktop window the lock must hide.
const SECRET: u32 = 0xd0_30_a0;

/// Maps the stand-in desktop window; returns the unlocked frame.
fn desktop(journey: &mut Journey) -> Frame {
    let client = journey.add_client();
    journey.client(client).create_window("secret", SECRET);

    journey.until_frame("the desktop window to draw", |frame| {
        frame.count(WHOLE, frame::rgb(SECRET), 2) > 10_000
    })
}

fn hidden(frame: &Frame) -> bool {
    frame.count(WHOLE, frame::rgb(SECRET), 2) == 0
}

/// Starts a lock client with `helper` and waits until it covers the desktop.
fn lock(journey: &mut Journey, helper: &std::path::Path, unlocked: &Frame) -> (usize, Frame) {
    let lock = lockgreet::launch(journey, LOCK, &lockgreet::lock_env(helper));
    journey.until("the lock to draw", |journey| {
        lockgreet::printed(journey.app(lock), "drawn") > 0
    });
    let locked = journey.until_frame("the lock to hide the desktop", |frame| {
        hidden(frame) && frame::max_difference(frame, unlocked, FIELD) > 20
    });

    (lock, locked)
}

/// Waits for `lock` to exit 0 and the desktop to come back unchanged.
fn unlocked(journey: &mut Journey, lock: usize, unlocked: &Frame) {
    assert!(journey.until_exit(lock), "the lock exits 0 once PAM grants");
    journey.until_frame("the desktop to return after unlock", |frame| {
        frame::max_difference(frame, unlocked, WHOLE) <= 2
    });
}

fn type_password(journey: &mut Journey) {
    journey.key("Ctrl+a");
    journey.text("journey");
    journey.key("Return");
}

#[test]
fn lock_password() {
    stilra_journey::run(&LOCK_PASSWORD, Options::default(), |journey| {
        let open = desktop(journey);
        let helper = lockgreet::lock_helper(&journey.home());
        let (lock, empty) = self::lock(journey, &helper, &open);

        journey.text("j");
        let first = journey.until_frame("a mask for the first character", |frame| {
            frame::max_difference(frame, &empty, ANSWER) > 35
        });
        journey.text("o");
        journey.until_frame("a second mask", |frame| {
            frame::max_difference(frame, &first, ANSWER) > 35
        });

        // A selection drag keeps the text cursor until the button is released outside.
        let [x, y, width, height] = FIELD;
        let middle = f64::from(y + height / 2);
        journey.input(Input::PointerTo {
            x: f64::from(x + width / 2),
            y: middle,
        });
        journey.until("the text cursor over the field", |journey| {
            lockgreet::cursor_shapes(journey.app(lock)).last() == Some(&lockgreet::SHAPE_TEXT)
        });
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: true,
        });
        journey.input(Input::PointerTo {
            x: f64::from(x - 97),
            y: middle,
        });
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: false,
        });
        let mut drag = None;
        journey.until("the arrow after the release", |journey| {
            drag = lockgreet::shapes_around_release(&journey.app(lock).log())
                .filter(|(_, after)| !after.is_empty());
            drag.is_some()
        });
        let (during, after) = drag.expect("released");
        assert!(
            during.is_empty(),
            "no cursor change before the release: {during:?}"
        );
        assert_eq!(
            after[0],
            lockgreet::SHAPE_DEFAULT,
            "the arrow after release"
        );

        type_password(journey);
        unlocked(journey, lock, &open);
    });
}

#[test]
fn lock_fingerprint() {
    stilra_journey::run(&LOCK_FINGERPRINT, Options::default(), |journey| {
        let open = desktop(journey);
        let home = journey.home();
        let helper = lockgreet::lock_helper(&home);
        std::fs::write(home.join("finger-match"), "").expect("match the fingerprint");
        std::fs::write(home.join("account-denied"), "").expect("restrict the account");
        let (lock, _) = self::lock(journey, &helper, &open);

        journey.key("Return");
        journey.until("PAM account management to deny", |journey| {
            lockgreet::printed(journey.app(lock), "denied") == 1
        });
        assert!(hidden(&journey.frame()), "a denied account stays locked");

        std::fs::remove_file(home.join("account-denied")).expect("lift the restriction");
        journey.key("Return");
        unlocked(journey, lock, &open);
    });
}

#[test]
fn lock_takeover() {
    stilra_journey::run(&LOCK_TAKEOVER, Options::default(), |journey| {
        let open = desktop(journey);
        let home = journey.home();
        let mut pending = lockgreet::Pending::new(&home);
        let (first, _) = lock(journey, &pending.helper, &open);

        journey.key("Return");
        journey.until("authentication to start", |_| pending.connected());
        journey.app(first).kill();
        journey.frames(1);
        assert!(
            hidden(&journey.frame()),
            "the session stays locked when its lock client dies"
        );
        journey.until("the PAM helper to end with its lock client", |_| {
            pending.ended()
        });

        let helper = lockgreet::lock_helper(&home);
        let (second, _) = lock(journey, &helper, &open);
        type_password(journey);
        unlocked(journey, second, &open);
    });
}

stilra_journey::catalog!(LOCK_PASSWORD, LOCK_FINGERPRINT, LOCK_TAKEOVER);
