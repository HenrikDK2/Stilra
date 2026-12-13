//! Exercise the real keymap, picker, portal and compositor together.
use super::*;

pub(super) const PAGES: Meta = Meta {
    name: "portal_shortcut_pages",
    risk: "Page Up/Down cannot be recorded or the app's preferred Prior/Next names fail",
    paths: &[
        "packages/wm/wm-core/src/config/combo.rs",
        "packages/wm/wm-portal-picker/src",
        "packages/wm/wm-portal/src/shortcuts",
    ],
    replaces: "",
    ..KEY
};

pub(super) const MOUSE: Meta = Meta {
    name: "portal_shortcut_mouse_chords",
    risk: "recording a modified side or primary button loses the modifiers or clicks Allow",
    ..PAGES
};

const CTRL: u32 = 29;
const SIDE: u32 = 275;
const LEFT: u32 = 272;
const RIGHT: u32 = 273;
const PAGE_UP: u32 = 104;
const PAGE_DOWN: u32 = 109;

fn tap(journey: &mut Journey, code: u32) {
    journey.send_key(code, true);
    journey.send_key(code, false);
}

fn chord(journey: &mut Journey, code: u32) {
    journey.send_key(CTRL, true);
    button(journey, code);
    journey.send_key(CTRL, false);
}

pub(super) fn button(journey: &mut Journey, code: u32) {
    for down in [true, false] {
        journey.input(Input::Button { code, down });
        journey.advance(std::time::Duration::ZERO);
    }
}

pub(super) fn verify(journey: &mut Journey, desk: &mut Desk, id: &str) {
    for member in ["Activated", "Deactivated"] {
        let message = signal(journey, desk, member);
        assert_eq!(
            message.body[..2],
            [Value::Path(SESSION.into()), s(id)],
            "{member} for the wrong shortcut"
        );
    }
}

fn record(journey: &mut Journey, desk: &mut Desk, id: &str, action: impl FnOnce(&mut Journey)) {
    let serial = bind(journey, desk, id, shortcut(id, "Push to talk", ""));
    portalshare::click(journey, RECORD.0, RECORD.1);
    action(journey);
    portalshare::click(journey, ALLOW.0, ALLOW.1);
    let answer = bound(&desk.reply(journey, serial));
    // BindShortcuts returns all bindings of this session, including earlier requests.
    let (_, description) = answer
        .iter()
        .find(|(bound, _)| bound == id)
        .unwrap_or_else(|| panic!("missing {id} in {answer:?}"));
    assert!(!description.is_empty(), "trigger missing for {id}");
    if matches!(id, "side" | "left" | "right") {
        assert!(description.starts_with("Ctrl+"), "lost Ctrl: {answer:?}");
    }
    desk.until(journey, "the dialog to close", |journey, _| {
        journey.layer("wm-share").is_none()
    });
}

pub(super) fn portal_shortcut_pages() {
    let options = Options {
        size: SIZE,
        ..Options::default()
    };
    stilra_journey::run(&PAGES, options, |journey| {
        let mut desk = boot(journey);
        for (id, code, alias) in [("up", PAGE_UP, "Prior"), ("down", PAGE_DOWN, "Next")] {
            record(journey, &mut desk, id, |j| tap(j, code));
            tap(journey, code);
            verify(journey, &mut desk, id);

            let trigger = format!("CTRL+{alias}");
            let serial = bind(
                journey,
                &mut desk,
                alias,
                shortcut(alias, "Switch channel", &trigger),
            );
            portalshare::click(journey, ALLOW.0, ALLOW.1);
            let answer = bound(&desk.reply(journey, serial));
            assert!(
                answer.iter().any(|(bound, _)| bound == alias),
                "missing {alias} in {answer:?}"
            );
            journey.send_key(CTRL, true);
            tap(journey, code);
            journey.send_key(CTRL, false);
            verify(journey, &mut desk, alias);
        }
    });
}

pub(super) fn portal_shortcut_mouse_chords() {
    let options = Options {
        size: SIZE,
        ..Options::default()
    };
    stilra_journey::run(&MOUSE, options, |journey| {
        let mut desk = boot(journey);
        for (id, code) in [("side", SIDE), ("left", LEFT), ("right", RIGHT)] {
            record(journey, &mut desk, id, |j| chord(j, code));
            chord(journey, code);
            verify(journey, &mut desk, id);
        }
    });
}

pub(super) fn allow_extras(journey: &mut Journey, desk: &mut Desk) {
    let title = [650, 310, 260, 42];
    desk.until_changed(journey, "modifier settings", title, 40, |j| {
        portalshare::click(j, 958, RECORD.1);
    });
    desk.until_changed(journey, "any extras checked", [642, 387, 36, 32], 40, |j| {
        portalshare::click(j, 670, 403);
    });
    desk.until_changed(journey, "return to approval", title, 40, |j| {
        portalshare::click(j, 966, 602);
    });
    portalshare::click(journey, ALLOW.0, ALLOW.1 + 8);
}

pub(super) fn hold_across_modifiers(journey: &mut Journey, desk: &mut Desk) {
    journey.send_key(CTRL, true);
    journey.send_key(42, true);
    journey.input(Input::Button {
        code: BTN_EXTRA,
        down: true,
    });
    let press = signal(journey, desk, "Activated");
    assert_eq!(
        press.body[..2],
        [Value::Path(SESSION.into()), s("push-to-talk")]
    );
    journey.send_key(CTRL, false);
    journey.send_key(56, true);
    // Drain preceding signals before releasing the physical button.
    let serial = desk.send(Desk::impl_call(
        SHORTCUTS,
        "ListShortcuts",
        vec![request("held"), Value::Path(SESSION.into())],
    ));
    desk.reply(journey, serial);
    assert!(
        desk.take(|m| m.interface.as_deref() == Some(SHORTCUTS))
            .is_none()
    );
    journey.input(Input::Button {
        code: BTN_EXTRA,
        down: false,
    });
    let release = signal(journey, desk, "Deactivated");
    assert_eq!(release.body[..2], press.body[..2]);
    journey.send_key(42, false);
    journey.send_key(56, false);
}

pub(super) const DECLARED: Meta = Meta {
    name: "portal_shortcut_declared",
    risk: "A configured button prompts at login, uses a stale saved key or remains grabbed after revocation",
    replaces: "",
    ..BUTTON
};

pub(super) fn portal_shortcut_declared() {
    let opts = Options {
        size: (400, 600),
        ..Options::default()
    };
    stilra_journey::run(&DECLARED, opts, |journey| {
        let config = stilra_journey::panel::xdg("XDG_CONFIG_HOME").join("stilra");
        let state = stilra_journey::panel::xdg("XDG_STATE_HOME").join("stilra");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            state.join("share-shortcuts"),
            format!("wm-share-shortcuts 1\n{APP}\tpush-to-talk\tBTN_EXTRA\n"),
        )
        .unwrap();
        let mut desk = boot(journey);
        std::fs::write(
            config.join("global-shortcuts"),
            format!("{APP}\tpush-to-talk\tANY+BTN_EXTRA\tkeyboard-recorder\n"),
        )
        .unwrap();
        let serial = desk.send(Desk::impl_call(
            SHORTCUTS,
            "BindShortcuts",
            vec![
                request("declare"),
                Value::Path(SESSION.into()),
                shortcut("push-to-talk", "Talk", "F14"),
                s(""),
                options(vec![]),
            ],
        ));
        assert_eq!(
            bound(&desk.reply(journey, serial)),
            [("push-to-talk".into(), "Any extras+Mouse 5".into())]
        );
        assert!(journey.layer("wm-share").is_none());
        hold_across_modifiers(journey, &mut desk);

        let list = desk.send(Message::call(
            portalshare::WM_PORTAL,
            portalshare::OBJECT,
            MANAGE,
            "List",
            vec![],
        ));
        let reply = desk.reply(journey, list);
        let [Value::Array(_, rows)] = reply.body.as_slice() else {
            panic!("{reply:?}")
        };
        assert_eq!(
            rows,
            &[Value::Struct(vec![
                s(APP),
                s("push-to-talk"),
                s("Talk"),
                s("ANY+BTN_EXTRA")
            ])]
        );

        let client = journey.add_client();
        journey.client(client).listen_for_input();
        journey.client(client).create_window("recorder", 0x30_20_10);
        journey.frames(2);
        let [x, y, w, h] = journey.window("recorder").rect.unwrap();
        journey.input(Input::PointerTo {
            x: f64::from(x + w / 2),
            y: f64::from(y + h / 2),
        });
        journey.frames(2);
        journey.client(client).take_input();
        let revoke = desk.send(Message::call(
            portalshare::WM_PORTAL,
            portalshare::OBJECT,
            MANAGE,
            "Revoke",
            vec![s(APP), s("push-to-talk")],
        ));
        assert_eq!(desk.reply(journey, revoke).kind, Kind::Return);
        for code in [SIDE, BTN_EXTRA] {
            button(journey, code);
            journey.roundtrip(client);
            assert_eq!(
                journey.client(client).take_input(),
                [(code, true), (code, false)]
            );
        }

        // The same app and action requesting Page Down still needs approval
        // while Mouse 5 remains configured.
        bind(
            journey,
            &mut desk,
            "again",
            shortcut("push-to-talk", "Push to Mute", "ANY+Page_Down"),
        );
        journey.frames(5);
        journey.shot("wrapped");
        journey.key("Escape");
    });
}
