use super::*;

#[test]
fn cut_requires_a_successful_export() {
    let mut edit = TextEdit::new("one💡".into(), 0);
    edit.select_all();
    let before = edit.selection();
    export_selection(&mut edit, ClipboardCommand::Cut, false, |_| {
        panic!("masked")
    });
    export_selection(&mut edit, ClipboardCommand::Cut, true, |value| {
        assert_eq!(value, "one💡");
        false
    });
    assert_eq!(edit.selection(), before);
    assert_eq!(edit.selected_text(), "one💡");
    export_selection(&mut edit, ClipboardCommand::Copy, true, |_| true);
    assert_eq!(edit.selection(), before);
    export_selection(&mut edit, ClipboardCommand::Cut, true, |_| true);
    assert_eq!(edit.value(), "");
}
