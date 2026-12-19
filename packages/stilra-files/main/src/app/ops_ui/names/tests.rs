use super::*;

#[test]
fn new_name_is_real_text_selected_whole_with_the_caret_at_its_end() {
    let edit = TextEdit::new("New folder".to_owned(), "New folder".len());

    assert_eq!(edit.value(), "New folder");
    assert_eq!(edit.selection(), 0.."New folder".len());
}

#[test]
fn name_edit_row_tracks_entry_across_reorders() {
    let mut entries = files_core::Entries::default();
    let alpha = entries
        .push("alpha".as_ref(), files_core::Kind::File)
        .unwrap();
    let zebra = entries
        .push("zebra".as_ref(), files_core::Kind::File)
        .unwrap();
    entries.view(files_core::Sort::default(), false, "");

    let edit = NameEdit {
        path: PathBuf::from("/tmp/zebra"),
        target: Some(zebra),
        placeholder: None,
        create: Kind::Rename,
        edit: TextEdit::new("zebra".into(), 5),
    };
    assert_eq!(edit.row(&entries), Some(1));

    let descending = files_core::Sort {
        descending: true,
        ..Default::default()
    };
    entries.view(descending, false, "");
    assert_eq!(entries.visible(), &[zebra, alpha]);
    assert_eq!(edit.row(&entries), Some(0));
}

#[test]
fn list_edit_box_starts_after_the_icon_so_it_never_covers_it() {
    use crate::app::grid::Grid;
    use stilra_app::{Size, ui::Rect};

    let layout = Layout::initial(
        Size {
            width: 900,
            height: 600,
        },
        200,
        Grid::default(),
        None,
        None,
    );
    let row = layout.list.cell(0, 0);
    let name = layout.fields(row)[0];
    let edit = layout.name_edit(row);
    let icon = Rect::new(
        name.x + stilra_app::ui::widgets::ITEM_ICON_INSET,
        name.y,
        layout.list_icon_size + 4,
        name.height,
    );

    assert!(edit.x >= icon.right(), "{edit:?} covers {icon:?}");
    assert!(edit.right() <= name.right());
}
