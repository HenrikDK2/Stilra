#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{Focus, Mode, Picker, PickerRequest, PointerTarget, Rect, save::Save};

mod text;

#[test]
fn save_name_returns_in_both_tab_directions_and_skips_disabled_submit() {
    let mut request = PickerRequest::files(".", vec![]);
    request.mode = Mode::SaveFile;
    let mut picker = Picker::new(request);
    assert_eq!(picker.focus, Focus::Name);
    for (reverse, next) in [
        (false, Focus::Cancel),
        (true, Focus::Name),
        (true, Focus::List),
        (true, Focus::Cancel),
    ] {
        picker.tab(reverse, false);
        assert_eq!(picker.focus, next);
    }
    picker.tab(false, true);
    assert_eq!(picker.focus, Focus::Submit);
}

#[test]
fn save_cursor_matches_field_and_skips_padding() {
    let mut request = PickerRequest::files(".", vec![]);
    request.mode = Mode::SaveFile;
    let picker = Picker::new(request);
    let footer = Rect::new(0, 320, 420, 88);
    let field = Save::field(footer);
    let hit = |x, y| picker.pointer_target(footer, x, y, || true);
    assert!(matches!(hit(field.x, field.y), PointerTarget::Text));
    assert!(matches!(
        hit(field.right(), field.y),
        PointerTarget::Captured(None)
    ));
}

#[test]
fn header_edit_and_modal_suspend_footer_focus_without_losing_it() {
    let mut request = PickerRequest::files(".", vec![]);
    request.mode = Mode::SaveFile;
    let mut picker = Picker::new(request);
    assert_eq!(picker.footer_focus(true), None);
    assert_eq!(picker.footer_focus(false), Some(Focus::Name));
    let path = std::env::current_exe().unwrap();
    let mut save = Save::new(path.file_name().unwrap());
    save.confirm_replacement(path);
    assert!(save.replacing());
    picker.save = Some(save);
    assert!(picker.modal());
    assert_eq!(picker.footer_focus(false), None);
    let footer = Rect::new(0, 320, 420, 88);
    let (x, y) = Save::field(footer).center();
    assert!(matches!(
        picker.pointer_target(footer, x, y, || true),
        PointerTarget::Captured(None)
    ));
}

#[test]
fn cancelled_picker_rejects_a_late_result() {
    for mode in [Mode::Single, Mode::SaveFile] {
        let mut request = PickerRequest::files(".", vec![]);
        request.mode = mode;
        let mut picker = Picker::new(request);
        let mut closed = true;

        picker.finish(&mut closed, vec!["late-file".into()]);

        assert!(closed);
        assert!(picker.result.is_empty());
    }
}

#[test]
fn picker_completion_keeps_the_first_accepted_result() {
    for mode in [Mode::Single, Mode::SaveFile] {
        let mut request = PickerRequest::files(".", vec![]);
        request.mode = mode;
        let mut picker = Picker::new(request);
        let mut closed = false;

        picker.finish(&mut closed, Vec::new());
        assert!(!closed);
        picker.finish(&mut closed, vec!["chosen-file".into()]);
        assert!(closed);
        picker.finish(&mut closed, vec!["late-file".into()]);
        assert_eq!(picker.result, [std::path::PathBuf::from("chosen-file")]);
    }
}

#[test]
fn wheel_captures_only_open_filter_and_does_not_commit_it() {
    let mut picker = Picker::new(PickerRequest::files(".", vec![]));
    let area = Rect::new(0, 240, 100, 24);
    let dropdown = super::Dropdown::new(area, 65)
        .in_menu(Rect::new(0, 0, 360, 320))
        .paged();
    picker.dropdown = Some((area, dropdown));
    assert!(!picker.page_filter(1., 0., false));
    picker.menu = Some(0);
    assert!(picker.page_filter(0.5, 0., false));
    assert_eq!(picker.menu, Some(0));
    assert!(picker.page_filter(0.5, 0., false));
    assert_eq!(picker.menu, Some(4));
    let (x, y) = dropdown.page_buttons(4).next().unwrap().1.center();
    assert!(matches!(
        picker.pointer_target(area, x, y, || true),
        PointerTarget::Captured(Some(super::Target::Page(-1)))
    ));
    assert_eq!(picker.filter, 0);
}

#[test]
fn stale_navigation_or_selection_cannot_publish_an_old_check() {
    let mut picker = Picker::new(PickerRequest::files(".", vec![]));
    let mut closed = false;
    for (generation, selection) in [(5, "a"), (4, "b")] {
        picker.checking = Some(super::Check {
            generation: 4,
            filter: 0,
            selection: vec!["a".into()],
        });
        picker
            .checked(
                &mut closed,
                generation,
                &[selection.into()],
                Ok(vec!["a".into()]),
            )
            .unwrap();
        assert!(!closed);
    }
    picker.checking = Some(super::Check {
        generation: 4,
        filter: 0,
        selection: vec!["a".into()],
    });
    let failure = std::io::Error::from(std::io::ErrorKind::NotFound);
    assert!(
        picker
            .checked(&mut closed, 4, &["a".into()], Err(failure))
            .is_err()
    );
    assert!(!closed && picker.result.is_empty());
    picker.checking = Some(super::Check {
        generation: 4,
        filter: 0,
        selection: vec!["b".into()],
    });
    picker
        .checked(&mut closed, 4, &["b".into()], Ok(vec!["b".into()]))
        .unwrap();
    assert!(closed);
    assert_eq!(picker.result, [std::path::PathBuf::from("b")]);
}

#[test]
fn picker_empty_and_last_selection_in_large_listing() {
    use files_view::{filter::Filter, list::List};
    let mut list = List::default();
    for i in 0..100_000 {
        list.entries
            .push(format!("file{i:05}").as_ref(), files_core::Kind::File)
            .unwrap();
    }

    list.entries.view(Default::default(), false, "");
    let picker = Picker::new(PickerRequest::files(".", vec![]));
    let mut filter = Filter::default();
    filter.begin(&list);
    assert!(!picker.has_selection(&list.entries, &filter, false));
    let selected = *list.entries.visible().last().unwrap();
    list.entries.select(selected, false);
    assert!(picker.has_selection(&list.entries, &filter, false));
    for (character, expected) in [('9', true), ('x', false)] {
        filter.query.as_mut().unwrap().insert(character);
        assert!(filter.text_changed());
        assert_eq!(
            picker.has_selection(&list.entries, &filter, false),
            expected
        );
    }
}
