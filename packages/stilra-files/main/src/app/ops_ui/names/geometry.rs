use super::{Kind, NameEdit};
use crate::app::layout::Layout;
use stilra_app::ui::{
    Brush,
    text::Style,
    widgets::{GridView, TextField},
};
impl NameEdit {
    pub(in crate::app::ops_ui) fn row(&self, entries: &files_core::Entries) -> Option<usize> {
        let id = self.target?;
        entries.visible().iter().position(|&entry| entry == id)
    }

    pub(super) fn contains(
        &self,
        layout: Layout,
        scroll: i32,
        entries: &files_core::Entries,
        x: i32,
        y: i32,
    ) -> bool {
        let list = layout.list.area();
        if !list.contains(x, y) {
            return false;
        }
        let row = self.row(entries);
        if row.is_none() && self.create == Kind::Rename {
            return false;
        }
        let cell = layout
            .list
            .cell(row.unwrap_or(0), if row.is_some() { scroll } else { 0 });
        if !cell.intersects(list) {
            return false;
        }
        if layout.name_edit(cell).intersection(list).contains(x, y) {
            return true;
        }
        // Wrapped grid caption edits can extend below `name_edit(cell)`.
        layout.columns.height == 0 && self.edit.pointer_over(x, y)
    }

    pub fn paint(&self, brush: &mut Brush, layout: Layout, scroll: i32, row: Option<usize>) {
        if row.is_none() && self.create == Kind::Rename {
            return;
        }
        let row = layout
            .list
            .cell(row.unwrap_or(0), if row.is_some() { scroll } else { 0 });

        if !row.intersects(layout.list.area()) || !row.intersects(brush.painter.clip()) {
            return;
        }

        if layout.columns.height == 0 {
            let clip = brush.painter.clip();
            brush
                .painter
                .set_clip(clip.intersection(layout.list.area()));
            self.edit
                .paint_wrapped(brush, GridView::label_area(row), true);
            brush.painter.set_clip(clip);
            return;
        }

        TextField::new(layout.name_edit(row))
            .style(Style::new(13, 500))
            .paint(brush, &self.edit, true);
    }
}
