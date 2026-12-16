use super::*;
use crate::{motion::Motion, table::Kind};
use stilra_ui::interact::EASE_NS;

fn child(pid: u32, parent: u32, cpu: f64) -> Process {
    Process {
        parent_pid: parent,
        scope: Scope::Background,
        ..process(pid, cpu)
    }
}

fn applications(processes: Vec<Process>) -> App {
    let mut app = App::new(DEFAULT_SIZE);
    app.received(Snapshot {
        processes,
        ..Snapshot::default()
    });
    app.scroll.set_animate(false);
    app
}

fn nested() -> App {
    applications(vec![
        process(5010, 0.1),
        child(5011, 5010, 2.0),
        child(5012, 5011, 8.0),
        child(5013, 5010, 1.0),
        process(5020, 9.0),
    ])
}

#[test]
fn control_arrows_move_focus_without_retargeting_an_action_after_reordering() {
    let mut app = nested();
    app.toggle_group(0);
    app.select(5, key::NONE);
    app.select(3, key::CTRL);
    let selected = app.selection.clone();
    for (sym, pid) in [
        (key::LEFT, 5011),
        (key::LEFT, 5010),
        (key::RIGHT, 5011),
        (key::RIGHT, 5012),
    ] {
        press(&mut app, sym, key::CTRL);
        assert_eq!(app.row(app.current().unwrap()).key.pid, pid);
        assert_eq!(app.selection, selected);
    }
    app.sort_by(1);
    app.open_menu(3, 120, 350);
    assert_eq!(app.selection, selected);
    app.dismiss();
    app.toggle_group(0);
    assert_eq!(app.targets().map(|p| p.key.pid).collect::<Vec<_>>(), [5020]);
    app.open_menu(0, 120, 350);
    press(&mut app, key::DELETE, key::NONE);
    assert!(app.menu.is_none() && app.dialog.is_some());
    assert_eq!(
        app.targets().map(|p| p.key.pid).collect::<Vec<_>>(),
        [5010, 5011, 5012, 5013]
    );
    assert!(app.request.is_none());
}

#[test]
fn aggregates_sort_by_totals_and_never_report_partial_rates() {
    let mut app = nested();
    assert_eq!(app.visible.len(), 2);
    assert_eq!(app.row(0).key.pid, 5010);
    assert_eq!(app.row(0).memory, 4 * 4096);
    assert_eq!(app.row(0).threads, 4);
    assert_eq!(app.row(0).cpu, Some(11.1));
    let mut snapshot = app.snapshot.clone();
    for p in &mut snapshot.processes {
        p.disk = Some(8.);
        if p.key.pid == 5011 {
            p.cpu = None;
            p.nice = 10;
            p.status = "Suspended";
        }
    }
    app.received(snapshot);
    assert_eq!(app.row(1).cpu, None);
    app.sort_by(5);
    assert_eq!(app.row(0).disk, Some(32.));
    assert_eq!(app.row(0).status, "Mixed");
    assert!(matches!(&app.visible[0].kind,Kind::Group(s) if s.mixed_priority));
    app.paused = true;
    app.toggle_group(0);
    app.select(1, key::NONE);
    let key = app.row(1).key;
    assert_eq!(app.targets().next().unwrap().disk, Some(8.));
    app.record_changes(Action::Priority(5), &BTreeSet::from([key]));
    assert_eq!(app.targets().next().unwrap().nice, 5);
    assert!(app.paused);
}

#[test]
fn invalid_parent_edges_cannot_merge_different_applications_or_repeat_a_task() {
    let mut a = process(6000, 1.);
    a.parent_pid = 6001;
    let mut b = process(6001, 1.);
    b.parent_pid = 6000;
    let mut foreign = child(6002, 6000, 4.);
    foreign.uid = foreign.uid.wrapping_add(1);
    let mut before = child(6003, 6001, 4.);
    before.key.start_ticks -= 1;
    let mut other = process(6004, 1.);
    other.parent_pid = 6000;
    let duplicate = child(6005, 6001, 4.);
    let app = applications(vec![
        a,
        b,
        foreign,
        before,
        other,
        duplicate.clone(),
        duplicate,
        child(6006, 6005, 4.),
        child(6007, 6007, 4.),
    ]);
    assert_eq!(app.visible.len(), 3);
    assert!(
        app.visible
            .iter()
            .all(|row| matches!(row.kind, Kind::Single))
    );
}

#[test]
fn replacement_root_does_not_inherit_disclosure_or_selection() {
    let mut app = nested();
    app.toggle_group(0);
    app.select(1, key::NONE);
    let mut changed = app.snapshot.clone();
    for row in &mut changed.processes {
        row.key.start_ticks += 1;
    }
    app.received(changed);
    assert_eq!(app.count(), 0);
    assert!(app.expanded.is_empty());
    assert_eq!(app.visible.len(), 2);
    assert!(!app.enabled(Hit::End));
}

#[test]
fn disclosure_reverses_without_idle_frames_or_reduced_motion_delay() {
    let mut app = nested();
    app.motion = Motion::new(EASE_NS);
    let root = app.row(0).key;
    assert!(!app.animate(0));
    app.toggle_group(0);
    assert!(app.animate(0));
    assert!(app.animate(EASE_NS / 2));
    assert_eq!(app.motion.disclosure(root, true), 0.5);
    app.toggle_group(0);
    assert!(app.animate(EASE_NS / 2));
    assert_eq!(app.motion.disclosure(root, false), 0.5);
    assert!(!app.animate(2 * EASE_NS));
    app.motion = Motion::new(0);
    app.toggle_group(0);
    assert!(!app.animate(3 * EASE_NS));
    assert_eq!(app.motion.disclosure(root, true), 1.);
}

#[test]
fn parent_context_menu_selects_only_its_members_open_or_closed() {
    use stilra_app::{
        ui::Text,
        wl::{BUTTON_RIGHT, PointerEvent},
    };
    let mut text = Text::new("Inter", "Noto Sans Mono");
    let mut app = nested();
    app.select(1, key::NONE);
    let (x, y) = app.layout.row(0).center();
    for pressed in [true, false] {
        app.pointer_event(
            PointerEvent::Button {
                button: BUTTON_RIGHT,
                pressed,
                x: x.into(),
                y: y.into(),
            },
            &mut text,
        );
    }
    assert_eq!(app.menu.as_ref().unwrap().title, "4 selected");
    assert_eq!(app.visible.len(), 6);
    app.dismiss();
    press(&mut app, 0xffc7, key::SHIFT);
    assert_eq!(app.menu.as_ref().unwrap().title, "4 selected");
    app.popup_action(Hit::Menu(Item::Suspend));
    let Some(Request::Change(Action::Suspend, keys, 0)) = app.request else {
        panic!("missing suspend request")
    };
    assert_eq!(
        keys.iter().map(|(key, _)| key.pid).collect::<Vec<_>>(),
        [5010, 5011, 5012, 5013]
    );
}

#[test]
fn foreign_process_retains_its_owner_for_authorization() {
    let mut app = fixture();
    let p = &mut app.snapshot.processes[0];
    p.scope = Scope::System;
    p.uid = p.uid.wrapping_add(1);
    let expected = (p.key, p.uid);
    app.open_menu(0, 120, 350);
    assert!(app.menu.as_ref().unwrap().title.contains("Protected"));
    for item in [Item::Priority, Item::Suspend, Item::End, Item::ForceEnd] {
        assert!(app.enabled(Hit::Menu(item)));
    }
    assert!(!app.enabled(Hit::Menu(Item::Resume)));
    app.popup_action(Hit::Menu(Item::Suspend));
    assert!(
        matches!(app.request,Some(Request::Change(Action::Suspend,keys,0)) if keys==[expected])
    );
}
