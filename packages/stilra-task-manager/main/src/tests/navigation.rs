use super::*;
use stilra_app::{
    ui::Text,
    wl::{BUTTON_LEFT, PointerEvent},
};

#[test]
fn divider_drag_clamps_even_outside_the_window_and_never_sorts() {
    let mut text = Text::hermetic();
    for width in [480, 690, 861, 1120] {
        let mut app = fixture();
        app.resize(Size::new(width, 600));
        let original = app.layout.columns;
        let y = f64::from(app.layout.header.center().1);
        let x = f64::from(original[0].right() - if width >= 960 { 12 } else { 6 });
        let button = |pressed, x| PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            x,
            y,
        };
        app.pointer_event(button(true, x), &mut text);
        app.pointer_event(PointerEvent::Move { x: -1000., y }, &mut text);
        let name = app.layout.columns[0].width;
        assert!(name >= 100 && name < original[0].width);
        assert!(app.cancel_press());
        assert_eq!(app.layout.columns, original);
        assert!(!app.cancel_press());
        app.pointer_event(button(true, x), &mut text);
        app.pointer_event(button(false, x - 36.), &mut text);
        assert_eq!(app.layout.columns[0].width, original[0].width - 36);
        assert_eq!(app.sort, 3);
        press(&mut app, 48, key::CTRL);
        assert_eq!(app.layout.columns, original);
        app.pointer_event(button(true, x), &mut text);
        app.pointer_event(PointerEvent::Move { x: x - 40., y }, &mut text);
        press(&mut app, key::ESC, key::NONE);
        app.pointer_event(button(false, x), &mut text);
        assert_eq!(app.layout.columns, original);
        assert_eq!(app.sort, 3);
    }
}

#[test]
fn replacing_a_process_cannot_extend_a_stale_range_or_move_focus_off_screen() {
    let mut app = fixture();
    app.select(2, key::NONE);
    press(&mut app, key::DOWN, key::CTRL);
    assert!(app.selected(2) && !app.selected(3));
    let mut changed = app.snapshot.clone();
    changed.processes[2].key.start_ticks += 1;
    changed.processes[3].cpu = Some(0.);
    app.received(changed);
    assert!(app.scroll.visible().contains(&19));
    assert_eq!(app.count(), 0);
    press(&mut app, key::UP, key::SHIFT);
    assert_eq!(app.count(), 2);
    assert!(app.selected(18) && app.selected(19));
    press(&mut app, key::HOME, key::CTRL);
    press(&mut app, 32, key::CTRL);
    assert_eq!(app.count(), 3);
    press(&mut app, key::PAGE_DOWN, key::CTRL_SHIFT);
    assert_eq!(app.count(), app.layout.capacity() + 3);
    press(&mut app, key::PAGE_UP, key::NONE);
    assert!(app.selected(0));
}

#[test]
fn disabled_submenu_neighbor_cannot_activate_a_hidden_priority() {
    let mut app = fixture();
    let mut text = Text::hermetic();
    app.open_menu(0, 100, 100);
    focus_menu(&mut app, Item::Priority);
    press(&mut app, key::RIGHT, key::NONE);
    let (x, y) = app
        .menu
        .as_ref()
        .unwrap()
        .rect(Item::Resume)
        .unwrap()
        .center();
    app.pointer_event(
        PointerEvent::Move {
            x: x.into(),
            y: y.into(),
        },
        &mut text,
    );
    assert!(app.menu.as_ref().unwrap().levels.is_none());
    press(&mut app, key::ENTER, key::NONE);
    assert!(app.request.is_none());
}

#[test]
fn hidden_header_focus_after_resize_stays_in_the_table() {
    let mut app = fixture();
    app.select(3, key::NONE);
    press(&mut app, 0xfe20, key::SHIFT);
    assert_eq!(app.focus, Hit::Column(7));
    app.resize(Size::new(480, 380));
    assert!(matches!(app.focus, Hit::Column(_)) && app.enabled(app.focus));
    press(&mut app, key::HOME, key::NONE);
    assert_eq!(app.focus, Hit::Column(0));
    let name = app.layout.columns[0];
    press(&mut app, key::LEFT, key::CTRL);
    assert!(app.layout.columns[0].width < name.width);
    press(&mut app, key::RIGHT, key::NONE);
    assert_eq!(app.focus, Hit::Column(2));
    press(&mut app, key::DOWN, key::NONE);
    assert_eq!(app.focus, Hit::Row(3));
    press(&mut app, 102, key::CTRL);
    press(&mut app, key::ESC, key::NONE);
    assert_eq!(app.focus, Hit::Row(3));
    assert!(app.selected(3));
}

#[test]
fn expanding_name_past_a_narrow_pid_retains_width_after_resizing_and_resets_on_double_click() {
    let mut app = fixture();
    let mut text = Text::hermetic();
    let original = app.layout.columns;
    let x = f64::from(app.layout.dividers()[1].unwrap());
    let y = f64::from(app.layout.header.center().1);
    let button = |pressed, x| PointerEvent::Button {
        button: BUTTON_LEFT,
        pressed,
        x,
        y,
    };
    app.pointer_event(button(true, x), &mut text);
    app.pointer_event(button(false, x + 72.), &mut text);
    assert_eq!(app.layout.columns[0].width, original[0].width + 72);
    app.resize(Size::new(480, 380));
    app.resize(DEFAULT_SIZE);
    assert_eq!(app.layout.columns[0].width, original[0].width + 72);
    for pressed in [true, false, true, false] {
        app.pointer_event(button(pressed, x + 72.), &mut text);
    }
    assert_eq!(app.layout.columns, original);
    assert_eq!(app.sort, 3);
}

pub(super) fn focus_menu(app: &mut App, target: Item) {
    for _ in Item::ORDER {
        if app.focus == Hit::Menu(target) {
            return;
        }
        press(app, key::DOWN, key::NONE);
    }
    panic!("cannot reach {target:?}");
}

#[test]
fn process_menu_order_labels_and_hits_agree() {
    let mut app = fixture();
    app.open_menu(0, 100, 100);
    let menu = app.menu.as_ref().unwrap();
    let rows = Menu::actions(&menu.title, true, false);
    let expected = [
        (Item::Details, "Details"),
        (Item::Copy, "Copy details"),
        (Item::Priority, "Set priority"),
        (Item::Suspend, "Suspend"),
        (Item::Resume, "Resume"),
        (Item::End, "End process"),
        (Item::ForceEnd, "Force end"),
    ];
    assert_eq!(rows.len(), expected.len() + 1);
    assert_eq!(rows[0].label, menu.title);
    for ((item, label), (rect, row)) in expected.into_iter().zip(menu.items.iter().zip(&rows[1..]))
    {
        let (x, y) = rect.center();
        assert_eq!(app.hit(x, y), Hit::Menu(item));
        assert_eq!(row.label, label);
    }
    for item in [
        Item::Details,
        Item::Copy,
        Item::Priority,
        Item::Suspend,
        Item::End,
        Item::ForceEnd,
    ] {
        assert_eq!(app.focus, Hit::Menu(item));
        press(&mut app, key::DOWN, key::NONE);
    }
    assert_eq!(app.focus, Hit::Menu(Item::Details));
}

#[test]
fn process_shortcuts_keep_copy_and_destructive_confirmation_distinct() {
    let mut app = fixture();
    app.select(0, key::NONE);
    app.select(1, key::SHIFT);
    app.open_menu(0, 100, 100);
    focus_menu(&mut app, Item::ForceEnd);
    press(&mut app, 99, key::CTRL);
    let Some(Request::Copy(text)) = app.request.take() else {
        panic!("missing copy request");
    };
    assert_eq!(text.lines().count(), 3);
    for popup in [false, true] {
        for (mods, label) in [(key::NONE, "End processes"), (key::SHIFT, "Force end")] {
            if popup {
                app.open_menu(0, 100, 100);
            }
            press(&mut app, key::DELETE, mods);
            assert_eq!(app.dialog.as_ref().unwrap().action, Some(label));
            assert_eq!(app.focus, Hit::Cancel);
            press(&mut app, key::ENTER, key::NONE);
            assert!(app.request.is_none());
            assert_eq!(app.count(), 2);
        }
    }
}

#[test]
fn accented_names_sort_as_they_search() {
    let mut app = fixture();
    app.snapshot.processes[0].name = "Éz".into();
    app.snapshot.processes[1].name = "éa".into();
    app.query.replace("É");
    app.sort_by(0);
    app.rebuild(true);
    assert_eq!(app.visible.len(), 2);
    assert_eq!(app.row(0).display_name(), "éa");
}
