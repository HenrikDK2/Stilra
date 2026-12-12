use super::{Focus, Mode, Picker, PickerRequest, PointerTarget, Rect, save::Save};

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
    assert!(save.choose(path.parent().unwrap()).is_none());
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
