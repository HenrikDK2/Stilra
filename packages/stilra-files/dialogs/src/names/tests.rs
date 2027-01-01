#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::layout::Layout;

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
    use crate::grid::Grid;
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

#[test]
fn inline_rename_contains_only_its_edit_box_so_clicks_outside_exit() {
    use crate::grid::Grid;
    use stilra_app::Size;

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
    let mut entries = files_core::Entries::default();
    let alpha = entries
        .push("alpha.txt".as_ref(), files_core::Kind::File)
        .unwrap();
    let beta = entries
        .push("beta.txt".as_ref(), files_core::Kind::File)
        .unwrap();
    entries.view(files_core::Sort::default(), false, "");

    let edit = NameEdit {
        path: PathBuf::from("/tmp/alpha.txt"),
        target: Some(alpha),
        placeholder: None,
        create: Kind::Rename,
        edit: TextEdit::new("alpha.txt".into(), 5),
    };

    let row0 = layout.list.cell(0, 0);
    let edit_rect = layout.name_edit(row0);
    let row1 = layout.list.cell(1, 0);
    let _ = beta;

    // Inside the rename box -> stays in rename.
    assert!(edit.contains(
        layout,
        0,
        &entries,
        edit_rect.center().0,
        edit_rect.center().1
    ));

    // Clicking another row, empty list space, sidebar, or header -> outside rename box (exits).
    assert!(!edit.contains(layout, 0, &entries, row1.center().0, row1.center().1));
    assert!(!edit.contains(
        layout,
        0,
        &entries,
        layout.list.area().center().0,
        layout.list.area().bottom() - 10
    ));
    assert!(!edit.contains(
        layout,
        0,
        &entries,
        layout.sidebar.center().0,
        layout.sidebar.center().1
    ));
    assert!(!edit.contains(
        layout,
        0,
        &entries,
        layout.header.center().0,
        layout.header.center().1
    ));
}

#[test]
fn scrolled_offscreen_or_clipped_rename_box_rejects_stale_and_out_of_list_clicks() {
    use crate::grid::Grid;
    use stilra_app::{
        Size,
        ui::{Scale, Shapes, Theme, Widgets},
    };

    let layout = Layout::initial(
        Size {
            width: 900,
            height: 400,
        },
        200,
        Grid::default(),
        None,
        None,
    );
    let mut entries = files_core::Entries::default();
    let alpha = entries
        .push("alpha.txt".as_ref(), files_core::Kind::File)
        .unwrap();
    for i in 0..20 {
        entries
            .push(format!("file-{i:02}.txt").as_ref(), files_core::Kind::File)
            .unwrap();
    }
    entries.view(files_core::Sort::default(), false, "");

    let edit = NameEdit {
        path: PathBuf::from("/tmp/alpha.txt"),
        target: Some(alpha),
        placeholder: None,
        create: Kind::Rename,
        edit: TextEdit::new("alpha.txt".into(), 5),
    };

    // Paint at scroll = 0 so `edit.edit` caches its pointer layout at row 0.
    let mut text = Text::hermetic();
    let theme = Theme::default();
    let mut shapes = Shapes::default();
    let mut pixels = vec![0u32; (layout.full.width * layout.full.height) as usize];
    Widgets::new(&mut text, &theme, &mut shapes).draw(
        &mut pixels,
        layout.full,
        Scale::ONE,
        |brush| edit.paint(brush, layout, 0, Some(0)),
    );

    let row0 = layout.list.cell(0, 0);
    let old_rect = layout.name_edit(row0);
    let (old_x, old_y) = old_rect.center();
    assert!(edit.edit.pointer_over(old_x, old_y));
    assert!(edit.contains(layout, 0, &entries, old_x, old_y));

    // Scroll row 0 completely off-screen: stale `pointer_over` must NOT keep rename open.
    let offscreen_scroll = row0.height * 3;
    assert!(!edit.contains(layout, offscreen_scroll, &entries, old_x, old_y));

    // Partially scroll row 0 behind the column header: clipped upper part rejects clicks,
    // visible lower part inside `layout.list.area()` still accepts clicks.
    let partial_scroll = row0.height / 2;
    let clipped_y = layout.columns.bottom() - 4;
    assert!(!edit.contains(layout, partial_scroll, &entries, old_x, clipped_y));
    let visible_y = layout.list.area().y + 6;
    assert!(edit.contains(layout, partial_scroll, &entries, old_x, visible_y));
}

#[test]
fn removed_rename_never_occupies_first_row_but_create_can() {
    let layout = Layout::initial(
        stilra_app::Size::new(900, 600),
        200,
        Default::default(),
        None,
        None,
    );
    let mut entries = files_core::Entries::default();
    entries
        .push("first".as_ref(), files_core::Kind::File)
        .unwrap();
    let id = entries
        .push("gone".as_ref(), files_core::Kind::File)
        .unwrap();
    entries.view(Default::default(), false, "");
    let mut edit = NameEdit {
        path: "/tmp/gone".into(),
        target: Some(id),
        placeholder: None,
        create: Kind::Rename,
        edit: TextEdit::new("draft".into(), 5),
    };
    entries.remove(id);
    let (x, y) = layout.name_edit(layout.list.cell(0, 0)).center();
    assert!(!edit.contains(layout, 0, &entries, x, y));
    edit.create = Kind::File;
    edit.target = None;
    assert!(edit.contains(layout, 0, &entries, x, y));
}
