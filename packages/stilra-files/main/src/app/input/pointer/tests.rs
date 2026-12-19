use super::context::is_current_folder_context_area;
use crate::app::{grid::Grid, layout::Layout};
use stilra_app::wl::Size;

#[test]
fn current_folder_context_area_covers_columns_and_empty_pathbar() {
    let size = Size {
        width: 900,
        height: 600,
    };
    let list_layout = Layout::initial(size, 200, Grid::default(), None, None);
    let col_pt = list_layout.columns.center();
    let path_pt = list_layout.path.center();

    assert!(is_current_folder_context_area(
        list_layout,
        false,
        false,
        false,
        col_pt
    ));
    assert!(is_current_folder_context_area(
        list_layout,
        false,
        false,
        false,
        path_pt
    ));
    assert!(!is_current_folder_context_area(
        list_layout,
        true,
        false,
        false,
        path_pt
    ));
    assert!(!is_current_folder_context_area(
        list_layout,
        false,
        true,
        false,
        path_pt
    ));
    assert!(!is_current_folder_context_area(
        list_layout,
        false,
        false,
        true,
        path_pt
    ));
    assert!(!is_current_folder_context_area(
        list_layout,
        false,
        false,
        false,
        list_layout.footer.center()
    ));

    let mut grid = Grid::default();
    grid.active = true;
    let grid_layout = Layout::initial(size, 200, grid, None, None);
    assert_eq!(grid_layout.columns.height, 0);
    assert!(!is_current_folder_context_area(
        grid_layout,
        false,
        false,
        false,
        col_pt
    ));
    assert!(is_current_folder_context_area(
        grid_layout,
        false,
        false,
        false,
        grid_layout.path.center()
    ));
}
