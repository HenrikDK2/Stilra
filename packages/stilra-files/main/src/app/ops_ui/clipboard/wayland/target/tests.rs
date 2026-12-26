use super::hit::list_or_chrome_drop_hit;
use crate::app::{grid::Grid, layout::Layout};
use files_core::{Entries, Kind, Sort};
use std::{ffi::OsStr, path::Path};
use stilra_app::wl::Size;

fn sample_layout(grid: bool) -> Layout {
    let mut g = Grid::default();
    g.active = grid;
    Layout::initial(
        Size {
            width: 900,
            height: 400,
        },
        200,
        g,
        None,
        None,
    )
}

#[test]
fn list_drop_targets_root_on_files_non_name_columns_and_column_header() {
    let layout = sample_layout(false);
    let mut entries = Entries::default();
    entries.push("docs".as_ref(), Kind::Directory).unwrap();
    entries.push("notes.txt".as_ref(), Kind::File).unwrap();
    entries.view(Sort::default(), false, "");
    let current = Path::new("/home/test");
    let list = layout.list.area();

    // Directory row: Name column targets the subfolder; Size/Modified/Type target root.
    let dir_cell = layout.list.cell(0, 0);
    let fields = layout.fields(dir_cell);
    let on_name = list_or_chrome_drop_hit(layout, &entries, 0, false, current, fields[0].center())
        .expect("name column hit");
    assert_eq!(on_name.parent, current);
    assert_eq!(on_name.child, Some(OsStr::new("docs")));
    assert_eq!(on_name.area, dir_cell.intersection(list));
    assert!(on_name.spring);

    for other_col in &fields[1..] {
        let hit = list_or_chrome_drop_hit(layout, &entries, 0, false, current, other_col.center())
            .expect("non-name column hit");
        assert_eq!(hit.parent, current);
        assert_eq!(hit.child, None);
        assert_eq!(hit.area, list);
        assert!(!hit.spring);
    }

    // File row targets current folder root instead of None.
    let file_cell = layout.list.cell(1, 0);
    let on_file = list_or_chrome_drop_hit(
        layout,
        &entries,
        0,
        false,
        current,
        layout.fields(file_cell)[0].center(),
    )
    .expect("file row drops into current folder");
    assert_eq!(on_file.parent, current);
    assert_eq!(on_file.child, None);
    assert_eq!(on_file.area, list);
    assert!(!on_file.spring);

    // Column header bar targets current folder root and highlights list.
    let on_columns =
        list_or_chrome_drop_hit(layout, &entries, 0, false, current, layout.columns.center())
            .expect("column header drops into current folder");
    assert_eq!(on_columns.parent, current);
    assert_eq!(on_columns.child, None);
    assert_eq!(on_columns.area, list);
    assert!(!on_columns.spring);
}

#[test]
fn grid_drop_targets_subfolder_anywhere_on_dir_tile_and_root_on_file_tile() {
    let layout = sample_layout(true);
    let mut entries = Entries::default();
    entries.push("docs".as_ref(), Kind::Directory).unwrap();
    entries.push("notes.txt".as_ref(), Kind::File).unwrap();
    entries.view(Sort::default(), false, "");
    let current = Path::new("/home/test");

    let dir_cell = layout.list.cell(0, 0);
    let hit = list_or_chrome_drop_hit(layout, &entries, 0, true, current, dir_cell.center())
        .expect("grid dir tile hit");
    assert_eq!(hit.child, Some(OsStr::new("docs")));
    assert!(hit.spring);

    let file_cell = layout.list.cell(1, 0);
    let hit = list_or_chrome_drop_hit(layout, &entries, 0, true, current, file_cell.center())
        .expect("grid file tile drops into root");
    assert_eq!(hit.child, None);
    assert_eq!(hit.area, layout.list.area());
}

#[test]
fn list_view_scroll_range_adds_two_trailing_rows_when_full() {
    let list_layout = sample_layout(false);
    let row_h = list_layout.list.cell(0, 0).height;
    assert_eq!(list_layout.max_scroll(0), 0);
    assert_eq!(list_layout.max_scroll(2), 0);

    let many = 30;
    let base = list_layout.list.max_scroll(many);
    assert_eq!(list_layout.max_scroll(many), base + 2 * row_h);

    let grid_layout = sample_layout(true);
    assert_eq!(
        grid_layout.max_scroll(many),
        grid_layout.list.max_scroll(many)
    );
}

#[test]
fn stationary_drag_tracks_reordered_folder() {
    let layout = sample_layout(false);
    let mut entries = Entries::default();
    entries.push("beta".as_ref(), Kind::Directory).unwrap();
    entries.view(Sort::default(), false, "");
    let at = layout.fields(layout.list.cell(0, 0))[0].center();
    let hit = |entries: &Entries| {
        let found =
            list_or_chrome_drop_hit(layout, entries, 0, false, Path::new("/root"), at).unwrap();
        (found.area, found.parent.join(found.child.unwrap()))
    };
    let before = hit(&entries);
    let id = entries.push("alpha".as_ref(), Kind::Directory).unwrap();
    entries.view(Sort::default(), false, "");
    let cached = super::Target {
        area: before.0,
        folder: before.1.clone(),
        spring_due: None,
        drive: false,
        pin: None,
    };
    let matches_cached = |entries: &Entries| {
        cached.matches_hit(
            &list_or_chrome_drop_hit(layout, entries, 0, false, Path::new("/root"), at).unwrap(),
        )
    };
    assert!(!matches_cached(&entries));
    let after = hit(&entries);
    assert_eq!(before.0, after.0);
    assert_ne!(before.1, after.1);
    entries.remove(id);
    assert_eq!(hit(&entries), before);
    assert!(matches_cached(&entries));
    let app = include_str!("../../../../mod.rs");
    for body in ["fn apply_filter_preserving", "fn finish_removal"] {
        assert!(
            app.split(body)
                .nth(1)
                .unwrap()
                .split("\n    }")
                .next()
                .unwrap()
                .contains("update_drop_action()")
        );
    }
}
