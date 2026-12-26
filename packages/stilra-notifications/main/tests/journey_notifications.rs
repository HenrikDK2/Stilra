//! Delivery, history, do-not-disturb and live config reload of the notification daemon.

use std::time::Duration;
use stilra_journey::{
    Control, Frame, Journey, Meta, Options, frame,
    notify::{CLOSED_BY_CALL, Desk, EXPIRED, Note, Row, Value},
};

const NOTIFICATIONS_DELIVERY: Meta = Meta {
    name: "notifications_delivery",
    risk: "a notification does not show, does not expire into history unread, a replacement \
           changes its id, do-not-disturb shows or drops a notification, or closing by call \
           reports another reason",
    doc: "docs/usage/apps.md#notifications",
    paths: &[
        "packages/stilra-notifications",
        "libs/services/notifications",
        "libs/toolkit/ui",
    ],
    replaces: "python journey notification_cases.py exercise (case notifications, history and \
               Do Not Disturb steps)",
    ..Meta::DEFAULT
};

const NOTIFICATIONS_RELOAD: Meta = Meta {
    name: "notifications_exclude_reload",
    risk: "a saved exclusion does not apply to a running daemon, or applies to other apps, or a \
           replacement from an excluded app still reaches history",
    doc: "docs/usage/configuration.md#validation-and-reload",
    paths: &[
        "packages/stilra-notifications",
        "libs/services/notifications",
    ],
    replaces: "python journey notification_cases.py exclusions (case notifications)",
    ..Meta::DEFAULT
};

const DAEMON: &str = env!("CARGO_BIN_EXE_stilra-notify");
/// Top-right card area on the default 1280x800 output (margin 12, width 320).
const TOAST: [i32; 4] = [948, 12, 320, 100];

fn shown(frame: &Frame, idle: &Frame) -> bool {
    frame::max_difference(idle, frame, TOAST) > 20
}

/// History rows by id: the daemon lists the newest first.
fn rows(rows: &[Row]) -> Vec<(u32, &str, &str, bool)> {
    let mut rows: Vec<_> = rows
        .iter()
        .map(|row| (row.id, row.summary.as_str(), row.body.as_str(), row.open))
        .collect();
    rows.sort_by_key(|row| row.0);

    rows
}

#[test]
fn notifications_delivery() {
    stilra_journey::run_with_env(
        &NOTIFICATIONS_DELIVERY,
        Options::default(),
        &[("WAYLAND_DEBUG", "client")],
        |journey: &mut Journey| {
            let mut desk = Desk::start();
            let daemon = desk.daemon(journey, DAEMON, "");
            let idle = journey.frame();

            // An ordinary notification shows, expires and stays in history unread.
            let id = desk.notify(
                journey,
                Note::new("Ordinary message", "Retained body after expiry").timeout(1500),
            );
            journey.until_frame("the toast to draw", |frame| shown(frame, &idle));
            journey.advance(Duration::from_millis(1500));
            let closed = desk.signal(journey, "NotificationClosed", id);
            assert_eq!(closed[1], Value::U32(EXPIRED));
            journey.until_frame("the toast to leave", |frame| !shown(frame, &idle));
            let (dnd, history) = desk.snapshot(journey);
            assert!(!dnd);
            assert_eq!(
                rows(&history),
                [(id, "Ordinary message", "Retained body after expiry", false)]
            );
            desk.history(journey, "Dismiss", vec![Value::U32(id)]);

            // Do Not Disturb holds the active toast, then coalesces missed ones.
            let active = desk.notify(journey, Note::new("Active", "Sticky"));
            journey.until_frame("the active toast", |frame| shown(frame, &idle));
            journey.settle();
            let commits = |j: &mut Journey| j.app(daemon).log().matches(".commit()").count();
            let before = commits(journey);
            assert!(before > 0);

            let (_, snapshot) = desk.snapshot(journey);
            assert!(snapshot.iter().any(|row| row.id == active && row.open));
            journey.settle();
            assert_eq!(
                commits(journey),
                before,
                "a history query leaves the popup untouched"
            );
            desk.history(journey, "SetDnd", vec![Value::Bool(true)]);
            journey.until_frame("DND to hide the toast", |frame| !shown(frame, &idle));
            desk.history(journey, "Dismiss", vec![Value::U32(active)]);

            let first = desk.notify(journey, Note::new("Missed first", "Original body"));
            let second = desk.notify(journey, Note::new("Missed second", "Other body"));
            let update = Note::new("Updated first", "New body").replaces(first);
            assert_eq!(
                desk.notify(journey, update),
                first,
                "a replacement keeps its id"
            );
            let (dnd, history) = desk.snapshot(journey);
            assert!(dnd);
            assert_eq!(
                rows(&history),
                [
                    (first, "Updated first", "New body", true),
                    (second, "Missed second", "Other body", true)
                ]
            );
            journey.frames(2);
            assert!(!shown(&journey.frame(), &idle), "nothing shows during DND");

            // Resuming does not replay; closing by call reports its reason.
            desk.history(journey, "SetDnd", vec![Value::Bool(false)]);
            let (dnd, history) = desk.snapshot(journey);
            assert!(!dnd);
            assert_eq!(history.len(), 2, "{history:?}");
            journey.frames(2);
            assert!(!shown(&journey.frame(), &idle), "no replay on resume");
            desk.close(journey, first);
            let closed = desk.signal(journey, "NotificationClosed", first);
            assert_eq!(closed[1], Value::U32(CLOSED_BY_CALL));

            for id in [first, second] {
                desk.history(journey, "Dismiss", vec![Value::U32(id)]);
            }

            assert!(desk.snapshot(journey).1.is_empty());
        },
    );
}

#[test]
fn notifications_exclude_reload() {
    stilra_journey::run(
        &NOTIFICATIONS_RELOAD,
        Options::default(),
        |journey: &mut Journey| {
            let mut desk = Desk::start();
            desk.daemon(journey, DAEMON, "");
            desk.watch_history();
            let entry = || Value::String("org.example.Excluded.desktop".into());
            desk.history(journey, "SetDnd", vec![Value::Bool(true)]);
            let note =
                |summary: &str, body: &str| Note::new(summary, body).hint("desktop-entry", entry());
            let original = desk.notify(journey, note("Original app", "Before reload"));

            desk.edit_config(journey, |text| {
                text.replacen(
                    "notifications {\n",
                    "notifications {\n    exclude = org.example.Excluded\n",
                    1,
                )
            });
            desk.broadcast(journey, "Changed");

            // The daemon watches the file itself; probe until the exclusion is live.
            loop {
                let probe = desk.notify(journey, note("Probe", "Awaiting reload"));
                let (_, rows) = desk.snapshot(journey);

                if rows.iter().all(|row| row.id != probe) {
                    break;
                }
            }

            let replacement = desk.notify(
                journey,
                note("Excluded replacement", "Private").replaces(original),
            );
            let other = desk.notify(journey, Note::new("Other app", "Still recorded"));
            assert_ne!(replacement, original, "an excluded replacement is a new id");
            let (dnd, history) = desk.snapshot(journey);
            assert!(dnd);
            let kept: Vec<_> = rows(&history)
                .into_iter()
                .filter(|row| row.1 != "Probe")
                .collect();
            assert_eq!(kept, [(other, "Other app", "Still recorded", true)]);
        },
    );
}

stilra_journey::catalog!(NOTIFICATIONS_DELIVERY, NOTIFICATIONS_RELOAD);
