//! Scrolling grid: cell geometry, visibility, keyboard stepping and the
//! scroll shadow at clipped edges.
use super::painter::Painter;
use stilra_ui::{Rect, Rgba};

#[derive(Clone, Copy, Debug)]
pub struct Grid {
    pub area: Rect,
    pub columns: i32,
    pub cell_height: i32,
    pub gap: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

impl Grid {
    pub fn cell_width(&self) -> i32 {
        (self.area.width - self.gap * (self.columns - 1)) / self.columns.max(1)
    }

    /// Cell `index` with the grid scrolled by `scroll` pixels.
    pub fn cell(&self, index: usize, scroll: i32) -> Rect {
        let column = index as i32 % self.columns;
        let row = index as i32 / self.columns;
        let x = self.area.x + column * (self.cell_width() + self.gap);
        let y = self.area.y + row * (self.cell_height + self.gap) - scroll;

        Rect::new(x, y, self.cell_width(), self.cell_height)
    }

    pub fn content_height(&self, count: usize) -> i32 {
        let rows = (count as i32 + self.columns - 1) / self.columns;

        (rows * (self.cell_height + self.gap) - self.gap).max(0)
    }

    pub fn max_scroll(&self, count: usize) -> i32 {
        (self.content_height(count) - self.area.height).max(0)
    }

    pub fn visible(&self, index: usize, scroll: i32) -> bool {
        self.cell(index, scroll).intersects(self.area)
    }

    /// Scroll that brings cell `index` fully into view.
    pub fn reveal(&self, index: usize, scroll: i32) -> i32 {
        let cell = self.cell(index, 0);
        let top = cell.y - self.area.y;
        let bottom = cell.bottom() - self.area.y;

        if top < scroll {
            top
        } else if bottom > scroll + self.area.height {
            bottom - self.area.height
        } else {
            scroll
        }
    }

    /// Index after an arrow press; stays put at the edges.
    pub fn step(&self, index: usize, count: usize, step: Step) -> usize {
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

    /// Cell under a point, if any.
    pub fn hit(&self, x: i32, y: i32, scroll: i32, count: usize) -> Option<usize> {
        if !self.area.contains(x, y) {
            return None;
        }

        (0..count).find(|&index| self.cell(index, scroll).contains(x, y))
    }
}

const SHADOW_DEPTH: i32 = 14;

impl Painter<'_> {
    /// Fading shadow at each edge where content is clipped.
    pub fn scroll_shadows(&mut self, area: Rect, scroll: i32, max_scroll: i32) {
        let strength = self.theme.shadow;

        for step in 0..SHADOW_DEPTH {
            let fade = (SHADOW_DEPTH - step) as u32;
            let alpha = (u32::from(strength.alpha) * fade / SHADOW_DEPTH as u32 / 2).min(255);
            let color = Rgba {
                alpha: alpha as u8,
                ..strength
            };

            if scroll > 0 {
                self.fill(Rect::new(area.x, area.y + step, area.width, 1), 0, color);
            }

            if scroll < max_scroll {
                self.fill(
                    Rect::new(area.x, area.bottom() - 1 - step, area.width, 1),
                    0,
                    color,
                );
            }
        }
    }
}
