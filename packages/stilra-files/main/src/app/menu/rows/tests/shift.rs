use super::{fixture_text, folder};
use crate::app::menu::rows::*;

#[test]
fn holding_shift_swaps_the_removal_row_and_releasing_swaps_it_back() {
    let mut data = folder(false, None);
    let last = |data: &crate::app::menu::MenuData| {
        let rows = data.declaration(false).rows();
        (rows.at(rows.len() - 1).0 == Choice::Delete, rows.len())
    };
    let (delete, count) = last(&data);
    assert!(!delete);

    data.kind = data.kind.with_shift(true);
    assert_eq!(data.kind.shift(), Some(true));
    assert_eq!(
        last(&data),
        (true, count),
        "same row count, so the popup keeps its size"
    );

    data.kind = data.kind.with_shift(false);
    assert_eq!(last(&data), (false, count));
    assert_eq!(MenuKind::Sort.with_shift(true).shift(), None);
}

#[test]
fn holding_shift_swaps_archive_extract_in_place_and_keeps_custom_layout() {
    use stilra_app::ui::{Scale, widgets::Menu};

    let mut data = folder(false, None);
    data.kind = MenuKind::archive(0, None, false);
    let base = data.declaration(false).rows();
    assert!(base.at(2).0 == Choice::ExtractHere);
    assert!(base.at(2).1.section && !base.at(2).1.is_shifted());
    let count = base.len();

    data.kind = data.kind.with_shift(true);
    let shifted = data.declaration(false).rows();
    assert_eq!(shifted.len(), count);
    assert!(shifted.at(2).0 == Choice::ExtractTrash);
    assert!(shifted.at(2).1.section && shifted.at(2).1.destructive && shifted.at(2).1.is_shifted());
    assert_eq!(shifted.at(2).1.shortcut, "Shift");

    // Archive popup_floor reserves width for "Extract and Trash Archive" + "Shift".
    let mut text = fixture_text();
    let floor = MenuKind::archive(0, None, false).popup_floor(&mut text, Scale::ONE, true);
    let shifted_width =
        Menu::popup_size(&mut text, Scale::ONE, shifted.len(), |i| shifted.at(i).1).0;
    assert!(
        floor >= shifted_width,
        "floor {floor} < shifted {shifted_width}"
    );

    // In Trash (`can_trash == false`), Shift does not swap ExtractHere to ExtractTrash.
    data.removal = MenuItem::file_removal(false);
    let in_trash = data.declaration(false).rows();
    assert!(in_trash.at(2).0 == Choice::ExtractHere);
    assert!(!in_trash.at(2).1.is_shifted());

    // Custom layout keeps both ExtractHere and ExtractTrash and never marks them shifted.
    data.removal = MenuItem::file_removal(true);
    let mut layout = crate::app::menu::Layout::default();
    let names = ["extract-here", "extract-trash"].map(String::from);
    assert!(layout.set("file", &names));
    data.layout = layout.resolve(data.kind, &[]);
    let custom = data.declaration(false).rows();
    assert_eq!(custom.len(), 2);
    assert!(custom.at(0).0 == Choice::ExtractHere && custom.at(1).0 == Choice::ExtractTrash);
    assert!(!custom.at(1).1.is_shifted());
}
