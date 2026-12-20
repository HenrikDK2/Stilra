use super::*;
use std::path::Path;
use stilra_app::wl::{KeyEvent, KeyMods};
use stilra_desktop::{
    DesktopEntry,
    search::{Matches, PathMatch},
};

fn fixture(seek: &mut Seek) {
    seek.results.update(
        Matches {
            generation: 0,
            scanning: false,
            apps: [DesktopEntry {
                name: "Faugus Launcher".into(),
                path: "/app data/applications/faugus.desktop".into(),
                ..DesktopEntry::default()
            }]
            .into(),
            files: vec![
                PathMatch {
                    path: "/home/sam/My Notes/Faugus launcher.txt".into(),
                    directory: false,
                },
                PathMatch {
                    path: "/home/sam/Downloads/Faugus".into(),
                    directory: true,
                },
            ],
        },
        Path::new("/home/sam"),
    );
}

fn key(seek: &mut Seek, sym: u32, mods: KeyMods) {
    let layout = Layout::new(crate::SIZE);
    seek.input(
        Input::Key(KeyEvent {
            key: 0,
            sym,
            text: None,
            mods,
            repeated: false,
        }),
        &layout,
    );
}

#[test]
fn control_return_opens_selected_parent() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    for (index, expected) in [
        "/app data/applications",
        "/home/sam/My Notes",
        "/home/sam/Downloads",
    ]
    .iter()
    .enumerate()
    {
        let mut seek = Seek::new(&search, &worker);
        fixture(&mut seek);
        for _ in 0..index {
            key(&mut seek, DOWN, KeyMods::CTRL);
        }
        key(&mut seek, RETURN, KeyMods::CTRL);
        assert!(matches!(seek.action, Some(Action::File(path)) if path == Path::new(expected)));
    }
}

#[test]
fn return_preserves_default_and_empty_actions() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    key(&mut seek, RETURN, KeyMods::CTRL);
    assert!(!seek.closing());
    fixture(&mut seek);
    key(&mut seek, RETURN, KeyMods::NONE);
    assert!(matches!(seek.action, Some(Action::App(_))));
    let mut seek = Seek::new(&search, &worker);
    fixture(&mut seek);
    key(&mut seek, DOWN, KeyMods::NONE);
    key(&mut seek, KP_ENTER, KeyMods::NONE);
    assert!(
        matches!(seek.action, Some(Action::File(path)) if path == Path::new("/home/sam/My Notes/Faugus launcher.txt"))
    );
}

#[test]
fn hint_follows_modifier_and_selection() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    fixture(&mut seek);
    assert_eq!(seek.action_hint(), "Open");
    seek.dirty = false;
    assert!(matches!(
        seek.update(KeyMods::CTRL),
        ControlFlow::Continue((true, _))
    ));
    assert_eq!(seek.action_hint(), "Open folder");
    key(&mut seek, DOWN, KeyMods::CTRL);
    assert_eq!(seek.selected, 1);
    assert_eq!(seek.action_hint(), "Open folder");
    seek.dirty = false;
    assert!(matches!(
        seek.update(KeyMods::NONE),
        ControlFlow::Continue((true, _))
    ));
    assert_eq!(seek.action_hint(), "Open");
    // The press carries its own state even if release lands in the same frame.
    key(&mut seek, KP_ENTER, KeyMods::CTRL);
    assert!(
        matches!(seek.action, Some(Action::File(path)) if path == Path::new("/home/sam/My Notes"))
    );
}

#[test]
fn shortcut_ignores_stale_results_and_keeps_calculator_copy() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    fixture(&mut seek);
    seek.searching = true;
    seek.results.stale = true;
    key(&mut seek, RETURN, KeyMods::CTRL);
    assert!(seek.action.is_none());
    assert!(
        seek.intent
            == Intent::WaitingToOpen {
                containing_folder: true
            }
    );
    seek.results.stale = false;
    let _ = seek.update(KeyMods::NONE);
    assert!(
        matches!(seek.action, Some(Action::File(path)) if path == Path::new("/app data/applications"))
    );
    let mut seek = Seek::new(&search, &worker);
    seek.query.replace("6 * 7");
    key(&mut seek, RETURN, KeyMods::CTRL);
    assert!(matches!(seek.action, Some(Action::Copy(answer)) if answer == "42"));
}

#[test]
fn other_modifiers_preserve_the_normal_action() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    for extra in [KeyMods::SHIFT, KeyMods::ALT, KeyMods::LOGO] {
        let mut seek = Seek::new(&search, &worker);
        fixture(&mut seek);
        let mods = KeyMods::CTRL.with(extra);
        let _ = seek.update(mods);
        assert_eq!(seek.action_hint(), "Open");
        key(&mut seek, RETURN, mods);
        assert!(matches!(seek.action, Some(Action::App(_))));
    }
}

#[test]
fn down_and_enter_before_refilter_reply_never_open_previous_file() {
    use std::{os::fd::AsFd, time::Duration};

    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    fixture(&mut seek);
    seek.query.replace("no-file-matches-this-query-657982");
    key(&mut seek, DOWN, KeyMods::NONE);
    key(&mut seek, RETURN, KeyMods::NONE);
    assert!(seek.results.stale && seek.action.is_none());

    // A reply may be the initial apps snapshot or the completed file scan.
    while seek.searching {
        assert!(stilra_sys::event::wait_readable(search.as_fd(), Duration::from_secs(5)).unwrap());
        let _ = seek.update(KeyMods::NONE);
        assert!(seek.action.is_none(), "opened a previous query's file");
    }
    assert!(seek.results.rows.is_empty());
    assert_eq!(seek.selected, 0);
}

#[test]
fn click_on_pending_results_does_not_queue_an_open() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    fixture(&mut seek);
    seek.query.replace("refilter");
    seek.input(
        Input::Pointer(PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed: true,
            x: 90.0,
            y: 145.0,
        }),
        &Layout::new(crate::SIZE),
    );
    assert!(seek.results.stale);
    assert!(seek.intent == Intent::Editing);
    assert!(seek.action.is_none());
}

#[test]
fn enter_copies_decimal_remainders_without_losing_nearby_values() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    for (query, expected) in [
        ("0.3 % 0.1", "0"),
        ("1 % 0.2", "0"),
        ("0.30000000000000001 % 0.1", "1e-17"),
        ("−(5.75) % -2.50", "-0.75"),
        ("9007199254740993 % 2", "1"),
        ("1 + 0.7 % 0.2 * 4", "1.4"),
        ("(3 + 2) % 2^2", "1"),
        ("3 % 10000000000000000000000000000000000000000", "3"),
    ] {
        let mut seek = Seek::new(&search, &worker);
        seek.query.replace(query);
        key(&mut seek, RETURN, KeyMods::default());
        assert!(
            matches!(seek.action, Some(Action::Copy(answer)) if answer == expected),
            "{query} should copy {expected}"
        );
    }
    for query in ["3 % 0.0", "3 / 0.0"] {
        assert_eq!(calculate(query), None);
    }
}

fn paths(names: &[&str]) -> Matches {
    Matches {
        generation: 0,
        scanning: false,
        apps: Default::default(),
        files: names
            .iter()
            .map(|name| PathMatch {
                path: Path::new("/home/sam").join(name),
                directory: true,
            })
            .collect(),
    }
}

#[test]
fn reduced_motion_reveals_fourth_row_through_the_next_tick() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    seek.motion.animate_scroll = false;
    seek.receive_matches(paths(&["a", "b", "c", "d"]), monotonic_ns());
    for _ in 0..3 {
        key(&mut seek, DOWN, KeyMods::NONE);
    }
    let grid = seek.layout.grid(view::content_height(&seek));
    assert_eq!(seek.selected, 3);
    assert_eq!(grid.cell(3, seek.scroll).bottom(), grid.area().bottom());
    assert!(!seek.scrolling.animating());
    let _ = seek.update(KeyMods::NONE);
    assert_eq!(grid.cell(3, seek.scroll).bottom(), grid.area().bottom());
}

#[test]
fn reordered_matches_keep_the_selected_path_at_its_screen_position() {
    let search = Search::start(8).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    seek.motion.animate_scroll = false;
    seek.receive_matches(paths(&["a", "b", "c"]), monotonic_ns());
    key(&mut seek, DOWN, KeyMods::NONE);
    let grid = seek.layout.grid(view::content_height(&seek));
    let before = grid.cell(seek.selected, seek.scroll);
    seek.receive_matches(paths(&["a", "x", "y", "b", "c", "d"]), monotonic_ns());
    let _ = seek.update(KeyMods::NONE);
    assert_eq!(seek.selected, 3);
    assert_eq!(grid.cell(seek.selected, seek.scroll), before);
    seek.receive_matches(paths(&["b", "c"]), monotonic_ns());
    let _ = seek.update(KeyMods::NONE);
    assert_eq!((seek.selected, seek.scroll), (0, 0));
    key(&mut seek, RETURN, KeyMods::NONE);
    assert!(matches!(seek.action, Some(Action::File(path)) if path == Path::new("/home/sam/b")));
}

#[test]
fn revision_and_copy_slots_cannot_alias_the_last_match() {
    let search = Search::start(crate::MATCH_LIMIT).unwrap();
    let worker = Worker::start(32).unwrap();
    let mut seek = Seek::new(&search, &worker);
    let last = 2 * crate::MATCH_LIMIT - 1;
    seek.hit_revision = usize::MAX;
    let before = seek.pointer_id(last);
    assert_eq!(before % STRIDE, last);
    assert_ne!(before, seek.pointer_id(COPY));
    seek.hit_revision = seek.hit_revision.wrapping_add(1);
    assert_ne!(before, seek.pointer_id(last));
    fixture(&mut seek);
    seek.results.stale = true;
    assert!(
        view::hit(&seek, &Layout::new(crate::SIZE), 95., 145.)
            .action()
            .is_none()
    );
}

mod displaced;
