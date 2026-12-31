use stilra_app::ui::{Brush, Rgba, Theme};

use files_dialogs::layout::Layout;

use crate::{
    grid::{self, Grid, Thumbnails},
    list::{Dates, List, RowMarks},
};

#[derive(Clone, Copy)]
pub struct View<'a> {
    pub layout: Layout,
    pub list: &'a List,
    pub theme: &'a Theme,
    pub background: Rgba,
    pub dates: Dates<'a>,
    pub cursor: Option<usize>,
    pub settled: bool,
    pub marks: RowMarks<'a>,
    pub item_animation: Option<u64>,
    /// Tile whose caption the name editor paints in place of its label.
    pub renaming: Option<usize>,
    pub cut: bool,
}

impl View<'_> {
    pub fn paint_content(
        self,
        brush: &mut Brush,
        grid: Grid,
        thumbs: &Thumbnails,
        labels: (&str, Option<&str>),
    ) {
        let Self {
            list,
            layout,
            cursor,
            ..
        } = self;

        if grid.active && !list.entries.visible().is_empty() {
            grid::paint(grid, brush, &self, thumbs);
        } else {
            let tiles = (thumbs, self.item_animation, cursor, self.renaming);
            list.paint_rows(brush, layout, labels, self.dates, tiles);
        }

        if self.cut {
            list.paint_cut(brush, layout, self.marks, self.background);
        }
    }
}
