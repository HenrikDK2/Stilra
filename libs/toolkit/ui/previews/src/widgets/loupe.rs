use crate::{Brush, Rect, Rgba, text::Style};

use super::Badge;

/// Source pixels shown per side; odd so one pixel sits in the middle.
pub const CELLS: i32 = 11;

/// Screen pixels per source pixel.
const CELL: i32 = 10;

/// Distance between cursor and loupe.
const GAP: i32 = 22;

const READOUT_HEIGHT: i32 = 26;
const READOUT_GAP: i32 = 6;
const RADIUS: i32 = 10;

/// Magnifier: a grid of enlarged pixels with the center one outlined and a
/// readout chip with a swatch below.
///
/// ```ignore
/// let at = Loupe::place(cursor, bounds);
/// Loupe::new(at, &grid, "#336699", center).paint(brush);
/// ```
pub struct Loupe<'a> {
    at: (i32, i32),
    grid: &'a [Rgba],
    readout: &'a str,
    swatch: Rgba,
}

impl<'a> Loupe<'a> {
    /// `grid` is `CELLS` x `CELLS` colors, row-major.
    pub fn new(at: (i32, i32), grid: &'a [Rgba], readout: &'a str, swatch: Rgba) -> Self {
        Self {
            at,
            grid,
            readout,
            swatch,
        }
    }

    /// Loupe and readout size.
    pub fn size() -> (i32, i32) {
        (CELLS * CELL, CELLS * CELL + READOUT_GAP + READOUT_HEIGHT)
    }

    /// Top-left of the loupe: below right of `cursor`, flipped to stay in `bounds`.
    pub fn place(cursor: (i32, i32), bounds: (i32, i32)) -> (i32, i32) {
        let (width, height) = Self::size();

        let x = if cursor.0 + GAP + width > bounds.0 {
            cursor.0 - GAP - width
        } else {
            cursor.0 + GAP
        };

        let y = if cursor.1 + GAP + height > bounds.1 {
            cursor.1 - GAP - height
        } else {
            cursor.1 + GAP
        };

        (x.max(0), y.max(0))
    }

    pub fn paint(self, brush: &mut Brush) {
        let (width, _) = Self::size();
        let (x, y) = self.at;
        let backing = Rect::new(x - 2, y - 2, width + 4, width + 4);
        let theme = brush.theme;

        brush.painter.fill(backing, RADIUS, theme.popover);

        for (index, color) in self.grid.iter().enumerate() {
            let column = index as i32 % CELLS;
            let row = index as i32 / CELLS;
            let cell = Rect::new(x + column * CELL, y + row * CELL, CELL, CELL);

            brush.painter.fill(cell, 0, *color);
        }

        let middle = Rect::new(x + CELLS / 2 * CELL, y + CELLS / 2 * CELL, CELL, CELL);
        let outer = Rect::new(middle.x - 1, middle.y - 1, CELL + 2, CELL + 2);

        brush.painter.ring(outer, 0, 1, theme.loupe_outer);
        brush.painter.ring(middle, 0, 1, theme.loupe_inner);
        brush.painter.ring(backing, RADIUS, 2, theme.border);

        let chip = Rect::new(x, y + width + READOUT_GAP, width, READOUT_HEIGHT);

        Badge::new(chip, self.readout)
            .glass()
            .style(Style::new(12, 500))
            .paint(brush);
        brush
            .painter
            .fill(Rect::new(chip.x + 8, chip.y + 6, 14, 14), 7, self.swatch);
    }
}
