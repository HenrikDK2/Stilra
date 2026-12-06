use stilra_app::ui::{Rect, ViewportGrid, widgets::GridView};
use stilra_app::wl::Size;

use super::grid::Grid;

const HEADER: i32 = 52;
const COLUMNS: i32 = 32;
const FOOTER: i32 = 30;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub full: Rect,
    pub header: Rect,
    pub path: Rect,
    pub sidebar: Rect,
    pub columns: Rect,
    pub footer: Rect,
    pub items: Rect,
    pub list: ViewportGrid,
    pub list_icon_size: i32,
}

impl Layout {
    pub fn new(size: Size, sidebar: i32, grid: Grid) -> Self {
        let width = size.width as i32;
        let height = size.height as i32;
        let footer = (height - FOOTER).max(HEADER + COLUMNS);
        let columns = if grid.active { 0 } else { COLUMNS };
        let list = Rect::from_edges(sidebar, HEADER + columns, width, footer);

        Self {
            full: Rect::new(0, 0, width, height),
            header: Rect::new(0, 0, width, HEADER),
            path: Rect::new(130, 10, (width - 354).max(1), 32),
            sidebar: Rect::from_edges(0, HEADER, sidebar, footer),
            columns: Rect::new(sidebar, HEADER, width - sidebar, columns),
            footer: Rect::from_edges(0, footer, width, height),
            items: list,
            list: grid.viewport(list),
            list_icon_size: grid.list_icon_size(),
        }
    }

    pub fn header_button(self, index: usize) -> Rect {
        let x = match index {
            0..=2 => 10 + 36 * index as i32,
            _ => self.full.right() - 114 + 36 * (index - 3) as i32,
        };

        Rect::new(x, 10, 32, 32)
    }

    pub fn view_toggle(self) -> Rect {
        Rect::new(self.full.right() - 186, 10, 68, 32)
    }

    pub fn fields(self, row: Rect) -> [Rect; 4] {
        let width = row.width;
        let name = (width * 47 / 100).max(140).min(width - 1);
        let size = (width - name) / 4;
        let modified = (width - name) * 2 / 5;

        [
            Rect::new(row.x, row.y, name, row.height),
            Rect::new(row.x + name, row.y, size, row.height),
            Rect::new(row.x + name + size, row.y, modified, row.height),
            Rect::new(
                row.x + name + size + modified,
                row.y,
                width - name - size - modified,
                row.height,
            ),
        ]
    }

    pub fn name_edit(self, row: Rect) -> Rect {
        if self.columns.height == 0 {
            GridView::label_area(row)
        } else {
            self.fields(row)[0].inset(3)
        }
    }
}
