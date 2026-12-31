use super::*;
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};
use stilra_app::{
    text_field::{self, ClipboardCommand, Paste},
    ui::{Painter, Shapes, Text, Theme},
    wl::{BUTTON_LEFT, KeyEvent, KeyMods, PointerEvent, Size},
};

fn picker(name: &OsStr) -> Picker {
    let mut request = PickerRequest::files(".", vec![]);
    request.mode = Mode::SaveFile;
    request.name = name.to_owned();
    Picker::new(request)
}

#[test]
fn save_name_editor_is_excluded_outside_its_focus_and_under_menus_or_modal() {
    let mut picker = picker(OsStr::new("saved.txt"));
    assert!(picker.active_edit().is_some());
    picker.focus = Focus::List;
    assert!(picker.active_edit().is_none());
    picker.focus = Focus::Name;
    picker.menu = Some(0);
    assert!(picker.active_edit().is_none());
    picker.menu = None;
    assert!(picker.active_edit().is_some());

    let path = std::env::current_exe().unwrap();
    let mut save = Save::new(path.file_name().unwrap());
    save.confirm_replacement(path);
    assert!(save.replacing());
    picker.save = Some(save);
    assert!(picker.active_edit().is_none());
}

#[test]
fn native_name_survives_caret_changes_and_unchanged_clipboard_text() {
    let native = OsStr::from_bytes(b"report-\xff.txt");
    let mut picker = picker(native);
    let edit = picker.active_edit().unwrap();
    edit.home();
    edit.end();
    edit.select_all();
    let copied = edit.selected_text().as_bytes().to_vec();
    picker.text_changed();
    assert_eq!(
        picker.save.as_ref().unwrap().filename(),
        Some(Path::new(native))
    );

    let edit = picker.active_edit().unwrap();
    let token = edit.begin_paste();
    assert!(Paste::new(token, copied).apply(edit));
    picker.text_changed();
    assert_eq!(
        picker.save.as_ref().unwrap().filename(),
        Some(Path::new(native))
    );
}

#[test]
fn cut_and_paste_changes_replace_the_native_name() {
    let native = OsStr::from_bytes(b"report-\xff.txt");
    let mut picker = picker(native);
    assert!(picker.active_edit().unwrap().replace(""));
    picker.text_changed();
    assert!(picker.save.as_ref().unwrap().filename().is_none());

    let edit = picker.active_edit().unwrap();
    let token = edit.begin_paste();
    assert!(Paste::new(token, b"new.txt".to_vec()).apply(edit));
    picker.text_changed();
    assert_eq!(
        picker.save.as_ref().unwrap().filename(),
        Some(Path::new("new.txt"))
    );
}

#[test]
fn save_edit_leaves_clipboard_shortcuts_for_the_shared_dispatcher() {
    let native = OsStr::from_bytes(b"report-\xff.txt");
    let mut save = Save::new(native);
    for symbol in ['c', 'x', 'v'] {
        let event = KeyEvent {
            key: 0,
            sym: u32::from(symbol),
            text: Some(symbol),
            mods: KeyMods::CTRL,
            repeated: false,
        };
        assert!(ClipboardCommand::for_key(event.sym, event.mods).is_some());
        assert!(!save.edit(event));
        assert_eq!(save.filename(), Some(Path::new(native)));
    }
}

#[test]
fn save_editor_uses_shared_press_drag_and_release() {
    let mut picker = picker(OsStr::new("saved.txt"));
    picker.focus = Focus::List;
    let layout = files_dialogs::layout::Layout::initial(
        Size::new(420, 420),
        160,
        files_dialogs::grid::Grid::default(),
        None,
        Some(Mode::SaveFile),
    );
    let mut text = Text::hermetic();
    let theme = Theme::default();
    let mut shapes = Shapes::default();
    let mut pixels = vec![0; 420 * 420];
    let mut painter = Painter::new(&mut pixels, (420, 420), 1, &mut shapes);
    picker.paint(
        &mut painter.widgets(&mut text, &theme),
        layout,
        true,
        false,
        |_| 0.0,
    );
    assert!(picker.active_edit().is_none());

    picker.focus = Focus::Name;
    let field = Save::field(layout.footer);
    let (x, y) = (f64::from(field.x), f64::from(field.center().1));
    let edit = picker.active_edit().unwrap();
    assert!(text_field::pointer(
        edit,
        &mut text,
        PointerEvent::Button {
            pressed: true,
            button: BUTTON_LEFT,
            x,
            y,
        }
    ));
    assert_eq!(edit.selection(), 0..0);
    assert!(edit.pointer_dragging());
    assert!(text_field::pointer(
        edit,
        &mut text,
        PointerEvent::Move {
            x: f64::from(field.right() + 1000),
            y,
        }
    ));
    assert_eq!(edit.selected_text(), "saved.txt");
    assert!(text_field::pointer(
        edit,
        &mut text,
        PointerEvent::Button {
            pressed: false,
            button: BUTTON_LEFT,
            x,
            y,
        }
    ));
    assert!(!edit.pointer_dragging());
}

#[test]
fn superseding_save_rejects_late_reply_and_keeps_new_check() {
    let mut save = Save::new(OsStr::new("a.txt"));
    save.checking((42, 2, 1));
    assert_eq!(save.cancel_check(), Some(42));
    save.checking((43, 2, 1));
    let path = Path::new("/tmp/a.txt");
    assert!(!save.accept_check((42, 2, 1), path));
    assert!(save.accept_check((43, 2, 1), path));
    assert!(!save.accept_check((43, 2, 1), path));
}

#[test]
fn editing_back_to_original_does_not_revive_a_save_check() {
    let mut picker = picker(OsStr::new("a.txt"));
    picker.save.as_mut().unwrap().checking((77, 1, 0));
    for name in ["b", "a.txt"] {
        let edit = picker.active_edit().unwrap();
        edit.select_all();
        assert!(edit.replace(name));
        assert_eq!(picker.text_changed(), (name == "b").then_some(77));
    }

    let mut save = picker.save.unwrap();
    assert_eq!(save.filename(), Some(Path::new("a.txt")));
    assert!(!save.accept_check((77, 1, 0), Path::new("/tmp/a.txt")));
    assert!(!save.replacing());
}
