#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use stilra_app::{keymap as key, wl::KeyEvent};

fn process(pid: u32, cpu: f64) -> Process {
    Process {
        kernel: false,
        parent_pid: 1,
        key: Key {
            pid,
            start_ticks: 12,
        },
        name: format!("Worker-{pid}"),
        nice: 0,
        threads: 1,
        identity: None,
        packaged_component: false,
        leader_state: 'R',
        status: "Running",
        uid: stilra_sys::peercred::effective_uid(),
        scope: Scope::Application,
        cpu: Some(cpu),
        memory: 4096,
        disk: None,
        network: None,
    }
}

pub(crate) fn fixture() -> App {
    let mut app = App::new(DEFAULT_SIZE);
    app.filter = 0;
    app.received(Snapshot {
        processes: (0..20)
            .map(|i| process(2_000_000 + i, 20. - f64::from(i)))
            .collect(),
        ..Snapshot::default()
    });
    app.scroll.set_animate(false);
    app
}

fn press(app: &mut App, sym: u32, mods: KeyMods) {
    app.key_event(KeyEvent {
        key: 0,
        sym,
        text: char::from_u32(sym).filter(|c| c.is_ascii()),
        mods,
        repeated: false,
    });
}

#[test]
fn refresh_sorts_new_rows_and_drops_reused_pid_from_selection() {
    let mut app = fixture();
    app.select(0, key::NONE);
    let mut changed = app.snapshot.clone();
    changed.processes[0].cpu = Some(0.0);
    changed.processes.push(process(2_100_000, 42.));
    app.received(changed);
    assert_eq!(app.row(0).key.pid, 2_100_000);
    assert_eq!(app.focus, Hit::Row(20));
    assert!(app.selected(20));
    let mut replacement = app.snapshot.clone();
    replacement.processes[20].key.start_ticks += 1;
    app.received(replacement);
    assert_eq!(app.count(), 0);
    assert!(!app.enabled(Hit::End));
    press(&mut app, key::DELETE, key::NONE);
    assert!(app.dialog.is_none());
}

#[test]
fn priority_sort_tracks_changes_and_missing_rates_stay_last() {
    let mut app = fixture();
    assert!(!app.enabled(Hit::Column(6)));
    app.sort_by(7);
    let mut snapshot = app.snapshot.clone();
    snapshot.processes[0].nice = 10;
    snapshot.processes[1].nice = -5;
    snapshot.processes[2].disk = Some(20.);
    app.received(snapshot);
    assert_eq!(app.row(0).nice, -5);
    assert_eq!(app.row(19).nice, 10);
    for _ in 0..2 {
        app.sort_by(5);
        assert_eq!(app.row(0).disk, Some(20.));
    }
}

#[test]
fn range_context_and_confirmation_only_target_eligible_selection() {
    let mut app = fixture();
    app.snapshot.processes[2].kernel = true;
    app.snapshot.processes[2].scope = Scope::System;
    app.select(1, key::NONE);
    app.select(3, key::SHIFT);
    app.select(5, key::CTRL);
    app.select(1, key::CTRL);
    assert_eq!(app.count(), 3);
    app.open_menu(3, 1100, 760);
    assert_eq!(app.count(), 3);
    assert!(app.menu.as_ref().unwrap().title.contains("1 protected"));
    app.popup_action(Hit::Menu(Item::ForceEnd));
    assert_eq!(app.focus, Hit::Cancel);
    assert!(app.request.is_none());
    press(&mut app, key::ENTER, key::NONE);
    assert!(app.request.is_none());
    assert_eq!(app.focus, Hit::Row(3));
    press(&mut app, key::DELETE, key::NONE);
    press(&mut app, key::TAB, key::NONE);
    press(&mut app, key::ENTER, key::NONE);
    let Some(Request::Change(Action::End, keys, 1)) = app.request else {
        panic!("missing end request")
    };
    assert_eq!(
        keys.iter().map(|(k, _)| k.pid).collect::<Vec<_>>(),
        [2_000_003, 2_000_005]
    );
}

#[test]
fn priority_keyboard_uses_checked_level_and_retains_selection() {
    let mut app = fixture();
    app.select(0, key::NONE);
    press(&mut app, key::DOWN, key::SHIFT);
    press(&mut app, 0xffc7, key::SHIFT);
    navigation::focus_menu(&mut app, Item::Priority);
    press(&mut app, key::RIGHT, key::NONE);
    assert_eq!(app.focus, Hit::Level(2));
    press(&mut app, key::DOWN, key::NONE);
    press(&mut app, key::ENTER, key::NONE);
    let Some(Request::Change(Action::Priority(5), keys, 0)) = app.request else {
        panic!("missing priority request")
    };
    assert_eq!(keys.len(), 2);
}

#[test]
fn search_scopes_select_all_copy_and_scroll_are_limited_to_visible_rows() {
    let mut app = fixture();
    app.snapshot.processes[0].scope = Scope::Background;
    press(&mut app, key::END, key::NONE);
    assert_eq!(app.scroll.first(), 10);
    press(&mut app, 102, key::CTRL);
    for ch in "WORKER-200000".chars() {
        press(&mut app, ch as u32, key::NONE);
    }
    assert_eq!(app.visible.len(), 10);
    assert_eq!(app.scroll.first(), 0);
    assert_eq!(app.count(), 0);
    app.filter = 1;
    app.rebuild(true);
    press(&mut app, key::ENTER, key::NONE);
    press(&mut app, 97, key::CTRL);
    press(&mut app, 99, key::CTRL);
    assert_eq!(app.count(), 9);
    let Some(Request::Copy(text)) = app.request else {
        panic!("missing copy request")
    };
    assert_eq!(text.lines().count(), 10);
    assert!(!text.contains("2000000"));
}

#[test]
fn copied_names_cannot_start_spreadsheet_formulas() {
    for name in ["=2*3", " +1", "  -4", "@SUM", "Firefox"] {
        let mut app = fixture();
        app.snapshot.processes[0].name = name.into();
        app.select(0, key::NONE);
        app.copy();
        let Some(Request::Copy(text)) = app.request else {
            panic!("missing copied table")
        };
        let field = text.lines().nth(1).unwrap().split('\t').next().unwrap();
        if name == "Firefox" {
            assert_eq!(field, name);
        } else {
            assert_eq!(field.strip_prefix('\''), Some(name));
        }
    }
}

#[test]
fn narrow_and_wide_controls_and_menus_fit() {
    let mut app = fixture();
    for width in [480, 560, 689, 690, 860, 861, 960, 1120, 1920] {
        let layout = Layout::new(Size::new(width, 380));
        assert!(layout.filters[3].right() < layout.details.x);
        assert!(layout.search.right() < layout.pause.x);
        assert!(layout.capacity() > 0);
        app.layout = layout;
        for x in [8, width as i32 / 4, width as i32 - 1] {
            app.open_menu(0, x, 370);
            app.levels(true);
            let menu = app.menu.as_ref().unwrap();
            let child = menu.levels.unwrap();
            assert_eq!(child, child.intersection(layout.bounds));
            let distance = (menu.bounds.x - child.right()).max(child.x - menu.bounds.right());
            assert_eq!(distance, 8);
            app.dismiss();
        }
    }
}

#[test]
fn unavailable_per_process_network_does_not_leave_an_empty_column_or_detail() {
    let mut app = fixture();
    assert!(app.layout.columns[6].is_empty());
    assert!(app.layout.cards.iter().all(|card| !card.is_empty()));
    app.select(2, key::NONE);
    app.show_details(0);
    assert!(
        !app.dialog
            .unwrap()
            .lines
            .iter()
            .any(|(label, _)| label == "Network")
    );
}

#[test]
fn both_sides_allow_pointer_travel_across_the_priority_gap() {
    use stilra_app::{ui::Text, wl::PointerEvent};
    let mut app = fixture();
    let mut text = Text::hermetic();
    for x in [20, 1100] {
        app.open_menu(2, x, 350);
        let menu = app.menu.as_ref().unwrap();
        let right = x < 500;
        let edge = if right {
            menu.bounds.right()
        } else {
            menu.bounds.x
        };
        let direction = if right { 1 } else { -1 };
        let y = menu.rect(Item::Priority).unwrap().center().1;
        for offset in -10..20 {
            app.pointer_event(
                PointerEvent::Move {
                    x: f64::from(edge + direction * offset),
                    y: f64::from(y),
                },
                &mut text,
            );
            assert!(app.menu.as_ref().unwrap().levels.is_some());
        }
        assert_eq!(app.hover, Hit::Level(4));
        assert!(app.request.is_none());
        app.dismiss();
    }
}

#[test]
fn paused_changes_only_update_successful_identities_and_keep_sort_order() {
    let mut app = fixture();
    app.paused = true;
    app.sort_by(7);
    app.select(19, key::NONE);
    let key = app.row(19).key;
    let applied = BTreeSet::from([key]);
    app.record_changes(Action::Priority(-5), &applied);
    assert_eq!(app.row(0).key, key);
    assert!(app.selected(0));
    app.record_changes(Action::Suspend, &applied);
    assert!(!app.enabled(Hit::Menu(Item::Suspend)));
    assert!(app.enabled(Hit::Menu(Item::Resume)));
    app.record_changes(Action::Resume, &applied);
    assert!(app.enabled(Hit::Menu(Item::Suspend)));
    assert!(!app.enabled(Hit::Menu(Item::Resume)));
    assert_eq!(app.row(1).nice, 0);
}
mod graphs;
mod navigation;

mod motion;

#[test]
fn process_actions_and_priorities_use_popup_rows() {
    use stilra_ui::widgets::Menu as Popup;
    let mut app = fixture();
    app.open_menu(2, 20, 40);
    app.levels(true);
    let menu = app.menu.as_ref().unwrap();
    for row in menu.items.iter().chain(&menu.choices) {
        assert_eq!(row.height, Popup::POPUP_ROW_HEIGHT);
    }
    assert_eq!(menu.choices[4].y, menu.rect(Item::Priority).unwrap().y);
    assert_eq!(menu.choices[4].bottom(), menu.choices[3].y);
}
mod applications;

#[test]
fn opens_applications_by_default() {
    assert_eq!(App::new(DEFAULT_SIZE).filter, 1);
}

#[test]
fn initial_view_applies_only_at_launch() {
    for (view, expected) in [
        ("all", 0),
        ("applications", 1),
        ("background", 2),
        ("system", 3),
        ("unknown", 1),
    ] {
        let source = format!("task-manager {{\n initial-view = {view}\n}}");
        let mut app = App::from_config(DEFAULT_SIZE, &source);
        assert_eq!(app.filter, expected);
        app.filter = (expected + 1) % 4;
        app.received(Snapshot::default());
        assert_eq!(app.filter, (expected + 1) % 4);
    }
}

mod appimage_tests;
mod components;
mod identity_tests;
mod popup_tests;
