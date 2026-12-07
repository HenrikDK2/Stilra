use stilra_app::{
    ui::{
        Rect, ViewportGrid,
        widgets::{GridView, ListColumns},
    },
    wl::Size,
};

use super::grid::Grid;
use stilra_desktop::file_picker::Mode;

const HEADER: i32 = 52;
const COLUMNS: i32 = 32;
const FOOTER: i32 = 30;
const COLUMN_GAP: i32 = 28;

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
    pub details: ListColumns<3>,
}

impl Layout {
    pub fn initial(size: Size, sidebar: i32, grid: Grid, picker: Option<Mode>) -> Self {
        Self::new(
            size,
            sidebar,
            grid,
            super::list::DEFAULT_DETAILS_WIDTHS,
            picker,
        )
    }

    pub fn new(
        size: Size,
        sidebar: i32,
        grid: Grid,
        details_widths: [i32; 3],
        picker: Option<Mode>,
    ) -> Self {
        let width = size.width as i32;
        let height = size.height as i32;

        let footer_height = match picker {
            Some(Mode::SaveFile) => 88,
            Some(_) => 48,
            None => FOOTER,
        };

        let footer = (height - footer_height).max(HEADER + COLUMNS);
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
            details: ListColumns::new(details_widths, COLUMN_GAP),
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
        let available = Rect::from_edges(row.x, row.y, row.right() - 8, row.bottom());
        let name_limit = (row.width * 40 / 100).max(72);
        let (name, [size, modified, kind]) = self.details.fields(available, name_limit);

        [name, size, modified, kind]
    }

    pub fn name_edit(self, row: Rect) -> Rect {
        if self.columns.height == 0 {
            GridView::label_area(row)
        } else {
            self.fields(row)[0].inset(3)
        }
    }
}
