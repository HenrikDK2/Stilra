use std::path::PathBuf;

use stilra_app::ui::{Rect, interact::PointerHit, widgets::DialogFrame};

use super::{Action, State, Target};

fn frame() -> DialogFrame {
    DialogFrame::new(Rect::new(0, 0, 568, 648)).with_header(76)
}

#[test]
fn close_button_closes_even_while_editing() {
    let mut state = State::new(vec![PathBuf::from("/tmp/a")]);
    let close = frame().close();
    let (x, y) = (close.x + close.width / 2, close.y + close.height / 2);
    assert!(matches!(
        state.hit(frame(), x, y),
        PointerHit::Action(Target::Close)
    ));

    state.work.editing = true;
    assert!(matches!(state.click(frame(), x, y), Some(Action::Close)));
}

#[test]
fn title_strip_moves_window() {
    let mut state = State::new(vec![PathBuf::from("/tmp/a")]);
    assert!(matches!(state.click(frame(), 120, 20), Some(Action::Move)));
    assert!(state.click(frame(), 120, frame().tabs().y + 60).is_none());
}

use super::super::copy::Field;
use stilra_app::{
    keymap as key,
    ui::{Scale, Shapes, Text, Theme, Widgets},
    wl::{KeyEvent, KeyMods},
};

fn render(state: &State, scale: Scale) {
    let area = Rect::new(0, 0, 568, 648);
    let bounds = area.scaled(scale);
    let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
    let mut text = Text::new("Inter", "Noto Sans Mono");
    Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
        &mut pixels,
        area,
        scale,
        |brush| {
            state.paint(brush, frame(), &stilra_time::TimeZone::utc(), true);
        },
    );
}

fn key(sym: u32, mods: KeyMods) -> KeyEvent {
    KeyEvent {
        sym,
        mods,
        text: None,
        key: 0,
        repeated: false,
    }
}

#[test]
fn property_copy_preserves_ellipsized_folder_and_separates_open_and_copy() {
    let folder = format!("/tmp/{} end", "名 xyz".repeat(18));
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let mut state = State::new(vec![PathBuf::from(&folder).join("file")]);
        render(&state, scale);
        let button = super::Page(frame().content()).group(0, 1).button(0);
        let (x, y) = button.center();
        assert!(
            matches!(state.click(frame(),x,y),Some(Action::Containing(path)) if path == std::path::Path::new(&folder))
        );
        assert!(matches!(
            state.click(frame(), button.x - 10, y),
            Some(Action::Copy(Field::Folder))
        ));
        assert_eq!(
            state.copy.value(Field::Folder).as_deref(),
            Some(folder.as_str())
        );
        assert!(state.key(key(99, key::CTRL)).is_none());
        assert!(state.key(key(key::TAB, key::NONE)).is_none());
        assert!(matches!(
            state.key(key(99, key::CTRL)),
            Some(Action::Copy(Field::Folder))
        ));
        assert!(state.key(key(key::TAB, key::CTRL)).is_none());
        assert!(state.copy.value(Field::Folder).is_none());
        assert!(state.key(key(99, key::CTRL)).is_none());
    }
}

#[test]
fn property_copy_skips_placeholders_and_unrepresentable_paths() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    for paths in [
        vec![PathBuf::from("/tmp/a"), PathBuf::from("/other/b")],
        vec![PathBuf::from(OsString::from_vec(
            b"/tmp/\xff/file".to_vec(),
        ))],
    ] {
        let mut state = State::new(paths);
        render(&state, Scale::ONE);
        state.copy.cycle(false);
        assert!(state.copy.focus.is_none());
        assert!(state.copy.value(Field::Folder).is_none());
    }
}

#[test]
fn property_copy_excludes_pending_checksums_and_nonlocal_devices() {
    use files_ops::properties::{Accounts, Entry, Properties, Storage};
    let mut state = State::new(vec![PathBuf::from("/tmp/photo.png")]);
    state.data = Some(Box::new(Properties {
        entries: vec![Entry {
            mode: 0o644,
            uid: 0,
            gid: 0,
            directory: false,
            regular: true,
            created: None,
            modified: 1,
            accessed: 2,
            link: None,
        }],
        choices: None,
        mime_description: None,
        program: false,
        accounts: Accounts {
            users: vec![],
            groups: vec![],
            login_uids: 1000..=65534,
            interactive_users: vec![],
        },
        details: vec!["Dimensions  960 × 720".into()],
        storage: vec![Storage {
            filesystem: "fuse".into(),
            mount: "/mnt/share".into(),
            device: "remote://host/path".into(),
            drive: None,
            space: None,
        }],
        preview: None,
    }));
    state.tab = 2;
    state.checksum_pending = Some(1);
    let digest = "d1f6".repeat(16);
    state.checksums[0] = Some(digest.clone());
    render(&state, Scale::ONE);
    assert_eq!(state.copy.value(Field::Checksum(0)), Some(digest));
    assert_eq!(state.copy.value(Field::Checksum(1)), None);
    assert_eq!(
        state.copy.value(Field::Media(0)).as_deref(),
        Some("960 × 720")
    );
    state.tab = 3;
    render(&state, Scale::ONE);
    assert_eq!(state.copy.value(Field::Checksum(0)), None);
    assert_eq!(
        state.copy.value(Field::Storage(4)).as_deref(),
        Some("/mnt/share")
    );
    assert_eq!(state.copy.value(Field::Storage(5)), None);
    assert_eq!(state.copy.value(Field::Storage(6)), None);
}
