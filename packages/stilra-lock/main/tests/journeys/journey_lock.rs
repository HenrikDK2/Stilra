//! The lock screen against the in-process compositor: password and pointer handling,
//! PAM account checks on the fingerprint path, and a crashed lock client failing closed.
//!
//! Initial lock clients start directly. The compositor launches the recovery client on
//! a private connection and supervises it through the PAM verdict and process exit.
//! `lock_keybind` proves Super+L starts the configured program; the idle lock the
//! compositor starts itself is the tier-2 case `lock_idle`. A test client window stands
//! for the private desktop the lock must hide.

use stilra_journey::{BUTTON_LEFT, Frame, Journey, Meta, Options, Pixels, frame, lockgreet};

const LOCK_PASSWORD: Meta = Meta {
    name: "lock_password",
    risk: "The lock leaves desktop content visible, draws no mask per typed character, \
           drops the text cursor during a selection drag that leaves the field, or exits \
           on the right password without unlocking",
    doc: "docs/usage/session.md#session-lock",
    paths: &[
        "packages/stilra-lock/main",
        "libs/facade/lock-screen/src/lib.rs",
        "libs/facade/app/surfaces/src/lock_views.rs",
        "packages/stilra-wm/lifecycle/src/session_lock.rs",
    ],
    replaces: "python journey shell_cases.py lock (steps 'show a masked character on the \
               fractional-scale lock screen', 'keep the password selection cursor until \
               release outside the field', password unlock)",
    ..Meta::DEFAULT
};

const LOCK_FINGERPRINT: Meta = Meta {
    name: "lock_fingerprint",
    risk: "An empty-field (fingerprint) unlock skips PAM account management, so a \
           restricted account unlocks, or an approved fingerprint does not unlock",
    doc: "docs/usage/session.md#session-lock",
    paths: &["packages/stilra-lock/main/src/auth.rs"],
    replaces: "python journey lock_policy.py check_fingerprint (case lock)",
    ..Meta::DEFAULT
};

const LOCK_TAKEOVER: Meta = Meta {
    name: "lock_takeover",
    risk: "A lock client killed during authentication unlocks the session or leaves its \
           PAM helper running, or a replacement lock cannot unlock or exposes password keycodes in profiles",
    doc: "docs/usage/session.md#session-lock",
    paths: &[
        "packages/stilra-wm/lifecycle/src/session_lock.rs",
        "packages/stilra-wm/lifecycle/src/session_lock/recovery.rs",
        "packages/stilra-lock/main/src/auth.rs",
    ],
    replaces: "python journey lock_policy.py helper_lifetime (case lock)",
    ..Meta::DEFAULT
};

const LOCK_DEVICE_LOSS: Meta = Meta {
    name: "lock_device_loss",
    risk: "After a Vulkan device loss the compositor stops presenting the lock screen's \
           updates (no mask for a typed character) or cannot unlock",
    doc: "docs/usage/display.md#renderer-selection-and-recovery",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/lifecycle/src/session_lock.rs",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/state/src",
    ],
    replaces: "python journey shell_cases.py lock (step 'show a masked character after \
               Vulkan device loss'; WM_TEST_DEVICE_LOST by the fixture's device-loss hook)",
    ..Meta::DEFAULT
};

const LOCK_KEYBIND: Meta = Meta {
    name: "lock_keybind",
    risk: "Super+L does not start the configured lock command, or starts it without the \
           session's Wayland display",
    doc: "docs/usage/session.md#session-lock",
    paths: &[
        "packages/stilra-wm/main/src/session/spawn.rs",
        "packages/stilra-wm/spawn/src/lib.rs",
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/settings/src/config",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/window/src/spawn.rs",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/state/src",
    ],
    replaces: "python journey shell_cases.py lock (step 'lock with Super+L', spawn part; \
               the started lock's own connection needs a listening socket: tier 2)",
    ..Meta::DEFAULT
};

const LOCK: &str = env!("CARGO_BIN_EXE_stilra-lock");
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
        journey.pointer_to(x + width / 2, middle);
        journey.until("the text cursor over the field", |journey| {
            lockgreet::cursor_shapes(journey.app(lock)).last() == Some(&lockgreet::SHAPE_TEXT)
        });
        journey.button(BUTTON_LEFT, true);
        journey.pointer_to(x - 97, middle);
        journey.button(BUTTON_LEFT, false);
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
        let printed = lockgreet::prepare_recovery(journey, LOCK);
        journey.app(first).kill();
        journey.frames(1);
        assert!(
            hidden(&journey.frame()),
            "the session stays locked when its lock client dies"
        );
        journey.until("the PAM helper to end with its lock client", |_| {
            pending.ended()
        });

        journey.until("the supervised replacement to draw", |_| printed("drawn"));
        assert!(hidden(&journey.frame()));
        let verify = lockgreet::record_keys(journey);
        journey.text("wrong");
        journey.key("Return");
        journey.until("the replacement to reject the wrong password", |_| {
            printed("denied")
        });
        assert!(hidden(&journey.frame()));
        type_password(journey);
        journey.until_frame(
            "PAM success and exit 0 to release the original desktop",
            |frame| frame::max_difference(frame, &open, WHOLE) <= 2,
        );

        // Both answers, two Returns and Ctrl+A, including every release.
        verify(journey, 2 * ("wrong".len() + "journey".len() + 4));
    });
}

#[test]
fn lock_device_loss() {
    // Fractional scale, as in shell_cases.py: the lock surface is composed (scaled), so
    // its updates go through the Vulkan submit the loss fails.
    let options = Options {
        config: "output {\n scale = 1.2\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&LOCK_DEVICE_LOSS, options, |journey| {
        let open = desktop(journey);
        let helper = lockgreet::lock_helper(&journey.home());
        let (lock, empty) = self::lock(journey, &helper, &open);
        assert!(journey.vulkan(), "composition starts on Vulkan");

        journey.lose_device_on_next_submit();
        journey.text("j");
        journey.until("the device loss to strike", |journey| {
            !journey.device_loss_pending()
        });
        let first = journey.until_frame("a mask after the device loss", |frame| {
            frame::max_difference(frame, &empty, WHOLE) > 35
        });
        assert!(journey.gpu_fallback(), "composition fell back to lavapipe");
        journey.text("o");
        journey.until_frame("a second mask on lavapipe", |frame| {
            frame::max_difference(frame, &first, WHOLE) > 35
        });

        type_password(journey);
        assert!(journey.until_exit(lock), "the lock exits 0 once PAM grants");
        // Lavapipe draws the window border's anti-aliasing slightly differently: compare
        // the window's inside.
        let inside = [8, 8, 1264, 784];
        journey.until_frame("the desktop to return after unlock", |frame| {
            frame::max_difference(frame, &open, inside) <= 2
        });
    });
}

#[test]
fn lock_keybind() {
    // The keybind is resolved when the config loads, before the case's home exists.
    let marker = std::env::temp_dir().join(format!("lock-keybind-{}", std::process::id()));
    let program = marker.with_extension("sh");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\necho \"$WAYLAND_DISPLAY\" > '{}'\n",
            marker.display()
        ),
    )
    .expect("write the lock stand-in");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o700);
    std::fs::set_permissions(&program, mode).expect("make it executable");
    let options = Options {
        config: format!("keybinds {{\n Mod+L = spawn {}\n}}\n", program.display()),
        ..Options::default()
    };

    stilra_journey::run(&LOCK_KEYBIND, options, |journey| {
        // `until` paces virtual time by real time only while an app runs; the command the
        // compositor starts is not one, so an idle stand-in app keeps the pacing.
        let pacer = journey.launch("sh", &["-c", "exec sleep 3600"]);
        journey.frames(1);
        assert!(!marker.exists(), "nothing starts the lock before Super+L");
        journey.key("Super+l");
        journey.until("Super+L to start the lock command", |_| {
            std::fs::read_to_string(&marker).is_ok_and(|display| display.ends_with('\n'))
        });
        let display = std::fs::read_to_string(&marker).expect("marker");
        assert_eq!(
            display.trim(),
            "wm-fixture",
            "the lock gets the session display"
        );
        journey.app(pacer).kill();
    });

    let _ = std::fs::remove_file(&marker);
    let _ = std::fs::remove_file(&program);
}

stilra_journey::catalog!(
    LOCK_PASSWORD,
    LOCK_FINGERPRINT,
    LOCK_TAKEOVER,
    LOCK_DEVICE_LOSS,
    LOCK_KEYBIND
);
