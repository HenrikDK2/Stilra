use super::{members::render, *};
use panel_system::zerotier::{Name, Peer, Peers, Presence, Source, Via};
use stilra_wlclient::{BUTTON_RIGHT, KeyMods};

const NET: &str = "8056c2e21c000001";

fn peer(id: &str, name: &str, source: Source, ip: &str) -> Peer {
    Peer {
        id: id.into(),
        name: Name {
            text: name.into(),
            source,
        },
        discovered: Name {
            text: "ANNS-PC".into(),
            source: Source::Announced(Via::NetBios),
        },
        addresses: vec![ip.into()],
        presence: Presence::Online,
        latency_ms: None,
        reach: None,
    }
}

fn listed() -> Snapshot {
    let mut data = online();
    data.networks[0].devices = None;
    data.networks[0].peers = Some(Peers {
        metrics: true,
        list: vec![
            peer(
                "1111111111",
                "ANNS-PC",
                Source::Announced(Via::NetBios),
                "10.1.0.40",
            ),
            peer("2222222222", "Mum (nick)", Source::Nickname, "10.1.0.23"),
        ],
    });
    data
}

fn shown(data: &Snapshot) -> View {
    let mut view = View {
        animate: Some(false),
        ..View::default()
    };
    view.navigate(Page::Details(NET.into(), None));
    render(&mut view, data);
    view
}

fn row(id: &str) -> Hit {
    Hit::Open(Page::Details(NET.into(), Some(id.into())))
}

fn rect_of(view: &View, hit: &Hit) -> Rect {
    view.targets.iter().find(|(_, h)| h == hit).unwrap().0
}

fn ip_of(view: &View, ip: &str) -> Rect {
    view.targets
        .iter()
        .find(|(_, h)| matches!(h, Hit::Copy(_, value) if value == ip))
        .unwrap()
        .0
}

fn key(view: &mut View, key: u32, text: Option<char>, data: &Snapshot) -> Option<Effect> {
    view.key(
        KeyEvent {
            key,
            sym: text.map_or(0, u32::from),
            text,
            mods: KeyMods::NONE,
            repeated: false,
        },
        data,
    )
}

fn type_text(view: &mut View, text: &str, data: &Snapshot) {
    for ch in text.chars() {
        assert!(key(view, 0, Some(ch), data).is_none());
    }
}

fn tap(view: &mut View, at: (i32, i32), button: u32, data: &Snapshot) -> Vec<Option<Effect>> {
    let (x, y) = (f64::from(at.0), f64::from(at.1));
    let mut effects = vec![view.pointer((x, y), PointerEvent::Move { x, y }, data)];
    for pressed in [true, false] {
        let event = PointerEvent::Button {
            button,
            pressed,
            x,
            y,
        };
        effects.push(view.pointer((x, y), event, data));
    }
    effects
}

fn nickname(effect: Option<Effect>) -> Option<(String, Option<String>)> {
    match effect {
        Some(Effect::Command(Command::Nickname(id, name))) => Some((id, name)),
        _ => None,
    }
}

fn rename_row(view: &mut View, id: &str, data: &Snapshot) {
    view.focus = Some(row(id));
    assert!(key(view, 60, None, data).is_none());
    assert!(view.rename.is_some(), "F2 renames the focused row");
}

#[test]
fn enter_commits_a_typed_name_and_the_row_keeps_the_keyboard() {
    let data = listed();
    let mut view = shown(&data);
    rename_row(&mut view, "1111111111", &data);
    assert_eq!(view.field.value(), "ANNS-PC");
    assert_eq!(view.field.selected_text(), "ANNS-PC", "all selected");
    type_text(&mut view, "Ann (office)", &data);
    let saved = key(&mut view, 28, None, &data);
    assert_eq!(
        nickname(saved),
        Some(("1111111111".into(), Some("Ann (office)".into())))
    );
    assert!(view.rename.is_none());
    assert!(view.focus == Some(row("1111111111")));
}

#[test]
fn escape_reverts_and_an_unchanged_name_sends_nothing() {
    let data = listed();
    let mut view = shown(&data);
    rename_row(&mut view, "1111111111", &data);
    type_text(&mut view, "Typo", &data);
    assert!(key(&mut view, 1, None, &data).is_none());
    assert!(view.rename.is_none());
    assert!(
        view.page == Page::Details(NET.into(), None),
        "Esc only ended the edit"
    );
    rename_row(&mut view, "1111111111", &data);
    assert!(key(&mut view, 28, None, &data).is_none());
    assert!(view.rename.is_none());
}

#[test]
fn clearing_restores_the_discovered_name_only_when_a_nickname_exists() {
    let data = listed();
    let mut view = shown(&data);
    rename_row(&mut view, "2222222222", &data);
    key(&mut view, 14, None, &data);
    view.field.clear();
    assert_eq!(
        nickname(key(&mut view, 28, None, &data)),
        Some(("2222222222".into(), None))
    );
    rename_row(&mut view, "1111111111", &data);
    view.field.clear();
    assert!(
        key(&mut view, 28, None, &data).is_none(),
        "nothing to clear"
    );
}

#[test]
fn invalid_input_never_enters_the_field() {
    let data = listed();
    let mut view = shown(&data);
    rename_row(&mut view, "1111111111", &data);
    view.field.clear();
    type_text(&mut view, "a\u{7}b\u{202e}c\u{200b}", &data);
    assert_eq!(view.field.value(), "abc");
    type_text(&mut view, &"x".repeat(60), &data);
    assert_eq!(view.field.value().chars().count(), 48);
}

#[test]
fn clicking_away_commits_and_clicking_the_field_keeps_editing() {
    let data = listed();
    let mut view = shown(&data);
    rename_row(&mut view, "2222222222", &data);
    render(&mut view, &data);
    type_text(&mut view, "Mum", &data);
    let field = rect_of(&view, &Hit::Field);
    let inside = tap(&mut view, field.center(), BUTTON_LEFT, &data);
    assert!(inside.iter().all(Option::is_none));
    assert!(view.rename.is_some());
    let other = rect_of(&view, &row("1111111111")).center();
    let outside = tap(&mut view, (other.0 - 80, other.1), BUTTON_LEFT, &data);
    assert_eq!(
        nickname(outside.into_iter().nth(1).unwrap()),
        Some(("2222222222".into(), Some("Mum".into())))
    );
    assert!(view.rename.is_none());
}

#[test]
fn clicking_the_address_copies_it_and_the_rest_of_the_row_still_opens_the_device() {
    let data = listed();
    let mut view = shown(&data);
    let ip = ip_of(&view, "10.1.0.40");
    let done = tap(&mut view, ip.center(), BUTTON_LEFT, &data);
    assert!(matches!(&done[2], Some(Effect::Copy(value)) if value == "10.1.0.40"));
    assert!(view.page == Page::Details(NET.into(), None));
    view.copied(true);
    assert_eq!(view.notice(), CopyFeedback::Copied);
    let body = rect_of(&view, &row("1111111111"));
    let done = tap(
        &mut view,
        (body.x + 60, body.center().1),
        BUTTON_LEFT,
        &data,
    );
    assert!(done.iter().all(Option::is_none));
    assert!(view.page == Page::Details(NET.into(), Some("1111111111".into())));
}

#[test]
fn the_address_is_a_keyboard_stop_that_copies_with_enter() {
    let data = listed();
    let mut view = shown(&data);
    view.focus = Some(row("1111111111"));
    key(&mut view, 15, None, &data);
    assert!(matches!(&view.focus, Some(Hit::Copy(_, ip)) if ip == "10.1.0.40"));
    assert!(matches!(key(&mut view, 28, None, &data), Some(Effect::Copy(ip)) if ip == "10.1.0.40"));
}

#[test]
fn the_row_menu_renames_resets_and_copies() {
    let data = listed();
    let mut view = shown(&data);
    let nick = rect_of(&view, &row("2222222222")).center();
    tap(&mut view, nick, BUTTON_RIGHT, &data);
    assert!(view.menu.is_some());
    render(&mut view, &data);
    let reset = view.menu.as_ref().unwrap().rows()(1);
    assert!(reset.enabled, "a nickname can be reset");
    assert!(key(&mut view, 108, None, &data).is_none());
    assert_eq!(
        nickname(key(&mut view, 28, None, &data)),
        Some(("2222222222".into(), None))
    );
    assert!(view.menu.is_none());

    let plain = rect_of(&view, &row("1111111111")).center();
    tap(&mut view, plain, BUTTON_RIGHT, &data);
    render(&mut view, &data);
    assert!(
        !view.menu.as_ref().unwrap().rows()(1).enabled,
        "nothing to reset"
    );
    key(&mut view, 108, None, &data);
    assert!(matches!(key(&mut view, 28, None, &data), Some(Effect::Copy(ip)) if ip == "10.1.0.40"));

    tap(&mut view, plain, BUTTON_RIGHT, &data);
    render(&mut view, &data);
    assert!(key(&mut view, 28, None, &data).is_none());
    assert!(view.rename.is_some(), "Rename starts the in-place edit");
}

#[test]
fn a_click_outside_the_menu_only_closes_it() {
    let data = listed();
    let mut view = shown(&data);
    let at = rect_of(&view, &row("1111111111")).center();
    tap(&mut view, at, BUTTON_RIGHT, &data);
    render(&mut view, &data);
    let corner = (view.viewport.x + 4, view.viewport.y + 2);
    let done = tap(&mut view, corner, BUTTON_LEFT, &data);
    assert!(done.iter().all(Option::is_none));
    assert!(view.menu.is_none());
    assert!(view.page == Page::Details(NET.into(), None));
}

#[test]
fn a_vanished_device_ends_the_edit_and_the_menu() {
    let mut data = listed();
    let mut view = shown(&data);
    rename_row(&mut view, "1111111111", &data);
    data.networks[0].peers.as_mut().unwrap().list.remove(0);
    view.refresh(&data);
    assert!(view.rename.is_none());
    render(&mut view, &data);
    let at = rect_of(&view, &row("2222222222")).center();
    tap(&mut view, at, BUTTON_RIGHT, &data);
    data.networks[0].peers.as_mut().unwrap().list.clear();
    render(&mut view, &data);
    assert!(view.menu.is_none());
}

#[test]
fn a_directory_and_a_live_list_together_show_the_live_rows() {
    let mut data = listed();
    data.networks[0].devices = Some(vec![Device {
        id: "1111111111".into(),
        name: "Directory name".into(),
        ..Device::default()
    }]);
    let view = shown(&data);
    assert!(view.targets.iter().any(|(_, h)| *h == row("2222222222")));
}

mod refresh;
