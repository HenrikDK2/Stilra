use crate::Rect;
use std::ops::Range;

/// Uniform logical cells in a clipped, vertically scrollable viewport.
///
/// ```text
/// use stilra_ui_core::{Rect, ViewportGrid};
///
/// let grid = ViewportGrid::in_rect(Rect::new(0, 0, 84, 30))
///     .columns(2).row_height(20).gap(4);
/// assert_eq!(grid.visible(6, 0), 0..4);
/// assert_eq!(grid.hit(42, 8, 0, 6), None);
/// assert_eq!(grid.reveal(2, 0), 14);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct ViewportGrid {
    area: Rect,
    columns: i32,
    height: i32,
    row_gap: i32,
    column_gap: i32,
    overhang: i32,
}

/// Direction of keyboard movement between cells.
///
/// ```text
/// use stilra_ui_core::{Rect, ViewportGrid, grid::Step};
///
/// let grid = ViewportGrid::in_rect(Rect::new(0, 0, 80, 60)).columns(2);
/// assert_eq!(grid.step(0, 4, Step::Down), 2);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

impl ViewportGrid {
    pub fn in_rect(area: Rect) -> Self {
        Self {
            area,
            columns: 1,
            height: 24,
            row_gap: 0,
            column_gap: 0,
            overhang: 0,
        }
    }

    pub fn columns(mut self, count: i32) -> Self {
        self.columns = count.max(1);
        self
    }

    pub fn row_height(mut self, height: i32) -> Self {
        self.height = height.max(1);
        self
    }

    pub fn gap(mut self, gap: i32) -> Self {
        self.row_gap = gap.max(0);
        self.column_gap = self.row_gap;

        self
    }

    /// Override horizontal spacing while retaining the row gap.
    pub fn column_gap(mut self, gap: i32) -> Self {
        self.column_gap = gap.max(0);
        self
    }

    pub fn area(self) -> Rect {
        self.area
    }

    pub fn cell_height(self) -> i32 {
        self.height
    }

    /// Scroll by whole rows in a viewport sized to whole rows.
    pub fn scroll_rows(self, count: usize, scroll: i32, rows: i32) -> i32 {
        (scroll + rows * self.pitch()).clamp(0, self.max_scroll(count))
    }

    pub fn row_at(self, scroll: i32) -> i32 {
        scroll / self.pitch()
    }

    fn cell_width(self) -> i32 {
        (self.area.width - self.column_gap * (self.columns - 1)).max(0) / self.columns
    }

    fn pitch(self) -> i32 {
        self.height + self.row_gap
    }

    pub fn cell(self, index: usize, scroll: i32) -> Rect {
        let column = index as i32 % self.columns;
        let row = index as i32 / self.columns;
        let width = self.cell_width();
        let x = self.area.x + column * (width + self.column_gap);
        let y = self.area.y + row * self.pitch() - scroll;

        Rect::new(x, y, width, self.height)
    }

    /// Extra scroll range below the last row, for a label that overlays past its cell.
    pub fn overhang(mut self, extra: i32) -> Self {
        self.overhang = extra.max(0);
        self
    }

    pub fn max_scroll(self, count: usize) -> i32 {
        let rows = count.div_ceil(self.columns as usize) as i32;
        let height = (rows * self.pitch() - self.row_gap).max(0);

        (height - self.area.height).max(0) + if count == 0 { 0 } else { self.overhang }
    }

    /// Scroll that brings a cell and `extra` pixels below it into view.
    pub fn reveal_with(self, index: usize, scroll: i32, extra: i32) -> i32 {
        let top = (index as i32 / self.columns) * self.pitch();
        let bottom = top + self.height + extra.max(0);

        if top < scroll {
            top
        } else if bottom > scroll + self.area.height {
            (bottom - self.area.height).min(top)
        } else {
            scroll
        }
    }

    /// Scroll by a fractional input delta, returning any unused fraction to the caller.
    pub fn scroll_by(self, count: usize, position: i32, delta: f64, fraction: &mut f64) -> i32 {
        let amount = *fraction + delta;
        *fraction = amount.fract();

        position
            .saturating_add(amount.trunc() as i32)
            .clamp(0, self.max_scroll(count))
    }

    /// Includes every partly visible row. Scroll is in logical pixels.
    pub fn visible(self, count: usize, scroll: i32) -> Range<usize> {
        self.visible_in(count, scroll, self.area)
    }

    /// Includes rows a surface-local clip touches, also those scrolled out of view.
    pub fn visible_in(self, count: usize, scroll: i32, clip: Rect) -> Range<usize> {
        if clip.is_empty() || self.cell_width() == 0 {
            return 0..0;
        }

        let pitch = self.pitch();
        let top = scroll + (clip.y - self.area.y);
        let first = (top + self.row_gap).div_euclid(pitch).max(0) as usize;
        let last = (top + clip.height - 1).div_euclid(pitch) + 1;
        let columns = self.columns as usize;

        (first * columns).min(count)..(last.max(0) as usize * columns).min(count)
    }

    /// Scroll that brings a cell into view.
    pub fn reveal(self, index: usize, scroll: i32) -> i32 {
        let top = (index as i32 / self.columns) * self.pitch();
        let bottom = top + self.height;

        if top < scroll {
            top
        } else if bottom > scroll + self.area.height {
            bottom - self.area.height
        } else {
            scroll
        }
    }

    /// Index after an arrow press. Stays put at the edges.
    pub fn step(self, index: usize, count: usize, step: Step) -> usize {
        let columns = self.columns as usize;

        let next = match step {
            Step::Left if !index.is_multiple_of(columns) => index - 1,
            Step::Right if index % columns + 1 < columns => index + 1,
            Step::Up if index >= columns => index - columns,
            Step::Down => index + columns,
            _ => index,
        };

        if next < count { next } else { index }
    }

    pub fn hit(self, x: i32, y: i32, scroll: i32, count: usize) -> Option<usize> {
        let width = self.cell_width();

        if width == 0 || !self.area.contains(x, y) {
            return None;
        }

        let column = (x - self.area.x) / (width + self.column_gap);
        let row = (y - self.area.y + scroll).div_euclid(self.pitch());

        if row < 0 || column >= self.columns {
            return None;
        }

        let index = row as usize * self.columns as usize + column as usize;

        (index < count && self.cell(index, scroll).contains(x, y)).then_some(index)
    }
}
