//! A second stilra-notify stands down without disturbing the session's daemon.

use stilra_journey::{
    Clock, Journey, Meta, Options,
    notify::{Desk, HISTORY_NAME, Kind, Note},
};

const NOTIFICATION_DUPLICATE: Meta = Meta {
    name: "notification_duplicate",
    risk: "a second stilra-notify keeps running, takes the public name, or leaves the \
           session's daemon unable to serve history",
    doc: "docs/behavior/behavior-surfaces.md#notifications",
    paths: &[
        "packages/notifications",
        "libs/services/notifications",
        "libs/protocol/dbus",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/notification_duplicate.py (case notification-duplicate)",
};

#[test]
fn notification_duplicate() {
    stilra_journey::run(
        &NOTIFICATION_DUPLICATE,
        Options::default(),
        |journey: &mut Journey| {
            let exe = env!("CARGO_BIN_EXE_stilra-notify");
            let mut desk = Desk::start();
            desk.daemon(journey, exe, "");
            let before = desk.notify(journey, Note::new("Before duplicate", "first daemon"));

            let address = desk.address().to_owned();
            let second = journey.launch_env(exe, &[], &[("DBUS_SESSION_BUS_ADDRESS", &address)]);
            assert!(
                journey.until_exit(second),
                "the duplicate daemon exits cleanly"
            );
            let log = journey.app(second).log();
            assert!(log.contains("stilra-notify already running"), "{log}");
            assert!(!log.contains("address in use"), "{log}");

            let after = desk.notify(journey, Note::new("After duplicate", "same daemon"));
            assert!(after > before, "the first daemon keeps numbering");
            let (_, rows) = desk.snapshot(journey);
            assert!(rows.iter().any(|row| row.id == before), "{rows:?}");

            let denied = desk.call(
                journey,
                (
                    "org.freedesktop.Notifications",
                    "/org/stilra/Notifications",
                    HISTORY_NAME,
                ),
                "Snapshot",
                vec![],
            );
            assert_eq!(
                denied.kind,
                Kind::Error,
                "history is not served on the public name"
            );
        },
    );
}

stilra_journey::catalog!(NOTIFICATION_DUPLICATE);
