//! The GlobalShortcuts portal backend: the first-approval dialog records a key or an
//! extra mouse button, wm fires `Activated` for the recorded trigger, and the manage
//! editor removes it again (`ShortcutsChanged`).

use stilra_journey::portalshare::{self, Desk, Kind, Message, Type, Value, options, response};
use stilra_journey::{Control, Journey, Meta, Options, Rect, frame};

const KEY: Meta = Meta {
    name: "portal_shortcut_key",
    risk: "a key recorded in the GlobalShortcuts dialog is not returned to the app, does not \
           fire Activated when pressed, or survives Remove in the manage editor",
    doc: "docs/usage/capture.md#screen-sharing",
    paths: &[
        "packages/stilra-wm/portal-shortcuts/src",
        "packages/stilra-wm/portal-picker/ui/src/bind/ui",
        "packages/stilra-wm/main/tests/unit/handlers/capture",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/capture-proto/src",
    ],
    replaces: "python journey portal_cases.py bind_shortcut (case portal, steps 'bind and \
               trigger a global shortcut', 'remove the trigger and keep the empty Remove \
               button inert')",
    ..Meta::DEFAULT
};

const BUTTON: Meta = Meta {
    name: "portal_shortcut_button",
    risk: "the GlobalShortcuts dialog accepts a bare left button (taking over the pointer), \
           or an extra mouse button recorded as a trigger does not fire Activated and \
           Deactivated",
    replaces: "python journey portal_buttons.py bind_button_shortcut (case portal, step \
               'bind a global shortcut to the extra mouse button')",
    ..KEY
};
const PAGES: Meta = Meta {
    name: "portal_shortcut_pages",
    risk: "Page Up/Down cannot be recorded or the app's preferred Prior/Next names fail",
    paths: &[
        "packages/stilra-wm/settings/src/config/combo.rs",
        "packages/stilra-wm/portal-picker/src",
        "packages/stilra-wm/portal-picker/ui/src",
        "packages/stilra-wm/portal-shortcuts/src",
    ],
    replaces: "",
    ..KEY
};

const MOUSE: Meta = Meta {
    name: "portal_shortcut_mouse_chords",
    risk: "recording a modified side or primary button loses the modifiers or clicks Allow",
    ..PAGES
};

const DECLARED: Meta = Meta {
    name: "portal_shortcut_declared",
    risk: "A configured button prompts at login, uses a stale saved key or remains grabbed after revocation",
    replaces: "",
    ..BUTTON
};

mod calls;
use calls::*;
mod shortcuts;
stilra_journey::catalog!(KEY, BUTTON, PAGES, MOUSE, DECLARED);

const SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
const MANAGE: &str = "org.stilra.PortalShortcuts";
const APP: &str = "org.stilra.JourneyCapture";
const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_1/keys";
const SIZE: (i32, i32) = (1670, 939);
/// Bind dialog points (portal_cases.py, portal_buttons.py; logical = output pixels here).
/// Keep targets inside both layouts: verified sessions include an extra line
/// about focused shortcuts, moving the row and actions 10 px lower.
const RECORD: (i32, i32) = (1027, 478);
const ALLOW: (i32, i32) = (989, 582);
/// Search shown (Ctrl+F): the card grows and rows and actions move down by this.
const SEARCH: i32 = 20;
/// The manage editor omits the permission question and persistence checkbox.
const REMOVE: (i32, i32) = (1003, 475);
const SAVE: (i32, i32) = (989, 539);
const BTN_EXTRA: u32 = 276;
/// The first row's label and keycaps, search hidden.
const ROW_LABEL: Rect = [635, 463, 100, 30];
const TRIGGER_RECT: Rect = [870, 459, 128, 38];
/// The manage editor's row label and keycaps.
const MANAGE_LABEL: Rect = [635, 465, 100, 20];
const MANAGE_TRIGGER: Rect = [787, 459, 120, 32];
/// The row label and keycaps with search shown (`SEARCH` lower).
const SEARCH_LABEL: Rect = [635, 483, 100, 30];
const SEARCH_TRIGGER: Rect = [870, 479, 128, 38];

#[test]
fn portal_shortcut_key() {
    let options_size = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&KEY, options_size, |journey: &mut Journey| {
        let mut desk = boot(journey);
        let blank = journey.frame();
        let serial = bind(
            journey,
            &mut desk,
            "bind",
            shortcut("capture-test", "Capture test", ""),
        );
        let opened = desk.until_frame(journey, "the shortcut row to paint", |frame| {
            frame::max_difference(&blank, frame, ROW_LABEL) > 40
        });

        // One shortcut hides search; Ctrl+F reveals it and the card grows to fit.
        let row = SEARCH_LABEL;
        desk.until_changed(journey, "Ctrl+F to show the search", ROW_LABEL, 40, |j| {
            j.key("Ctrl+f");
        });
        let shown = desk.until_frame(journey, "the row below the search", |frame| {
            frame::max_difference(&opened, frame, row) > 40
        });

        // The search field filters rows: a miss hides the row, a match shows it again.
        desk.until_changed(journey, "a missed search to hide the row", row, 40, |j| {
            j.text("broken");
        });
        journey.key("Shift+Home");
        journey.text("capture");
        desk.until_frame(journey, "a matching search to show the row", |frame| {
            frame::max_difference(&shown, frame, row) <= 8
        });

        desk.until_changed(journey, "the key to be recorded", SEARCH_TRIGGER, 40, |j| {
            portalshare::click(j, RECORD.0, RECORD.1 + SEARCH);
            j.key("Ctrl+Shift+j");
        });
        portalshare::click(journey, ALLOW.0, ALLOW.1 + SEARCH);
        let answer = bound(&desk.reply(journey, serial));
        assert_eq!(answer.len(), 1, "{answer:?}");
        assert_eq!(answer[0].0, "capture-test");
        assert!(
            !answer[0].1.is_empty(),
            "recorded key has no trigger description"
        );

        journey.key("Ctrl+Shift+j");
        let activated = signal(journey, &mut desk, "Activated");
        assert_eq!(
            activated.body[..2],
            [Value::Path(SESSION.into()), s("capture-test")],
            "Activated for the wrong shortcut"
        );

        // The manage editor: Remove clears the trigger, Allow saves it.
        let manage = Message::call(
            portalshare::WM_PORTAL,
            portalshare::OBJECT,
            MANAGE,
            "Manage",
            vec![s(APP)],
        );
        let serial = desk.send(manage);
        let reply = desk.reply(journey, serial);
        assert_eq!(reply.kind, Kind::Return, "Manage: {reply:?}");
        desk.until(journey, "the manage editor", |journey, _| {
            journey.layer("wm-share").is_some()
        });
        desk.until_frame(journey, "the editor row to paint", |frame| {
            frame::max_difference(&blank, frame, MANAGE_LABEL) > 40
        });
        desk.until_changed(
            journey,
            "Remove to clear the trigger",
            MANAGE_TRIGGER,
            40,
            |j| {
                portalshare::click(j, REMOVE.0, REMOVE.1);
            },
        );
        portalshare::click(journey, SAVE.0, SAVE.1);
        let changed = signal(journey, &mut desk, "ShortcutsChanged");
        let Some(Value::Array(_, entries)) = changed.body.get(1) else {
            panic!("ShortcutsChanged body {changed:?}");
        };

        let entries: Vec<_> = entries.iter().map(entry).collect();
        assert_eq!(
            entries,
            [("capture-test".to_owned(), String::new())],
            "trigger survived Remove"
        );
    });
}

#[test]
fn portal_shortcut_button() {
    let options_size = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&BUTTON, options_size, |journey: &mut Journey| {
        let mut desk = boot(journey);

        // A bare left button would take over the pointer: refused, left out of the answer.
        let serial = bind(
            journey,
            &mut desk,
            "left",
            shortcut("bare-left", "Push to talk", "BTN_LEFT"),
        );
        portalshare::click(journey, ALLOW.0, ALLOW.1);
        assert_eq!(
            bound(&desk.reply(journey, serial)),
            [],
            "bare left button accepted"
        );
        desk.until(journey, "the dialog to close", |journey, _| {
            journey.layer("wm-share").is_none()
        });

        let blank = journey.frame();
        let serial = bind(
            journey,
            &mut desk,
            "extra",
            shortcut("push-to-talk", "Push to talk", ""),
        );
        desk.until_frame(journey, "the shortcut row to paint", |frame| {
            frame::max_difference(&blank, frame, ROW_LABEL) > 40
        });
        desk.until_changed(
            journey,
            "the extra button to be recorded",
            TRIGGER_RECT,
            40,
            |j| {
                portalshare::click(j, RECORD.0, RECORD.1);
                shortcuts::button(j, BTN_EXTRA);
            },
        );
        shortcuts::allow_extras(journey, &mut desk);
        let answer = bound(&desk.reply(journey, serial));
        assert_eq!(
            answer,
            [("push-to-talk".to_owned(), "Any extras+Mouse 5".to_owned())],
            "extra button not recorded"
        );

        shortcuts::hold_across_modifiers(journey, &mut desk);
        shortcuts::button(journey, BTN_EXTRA);
        shortcuts::verify(journey, &mut desk, "push-to-talk");
    });
}

#[test]
fn portal_shortcut_pages() {
    shortcuts::portal_shortcut_pages();
}

#[test]
fn portal_shortcut_mouse_chords() {
    shortcuts::portal_shortcut_mouse_chords();
}

#[test]
fn portal_shortcut_declared() {
    shortcuts::portal_shortcut_declared();
}
