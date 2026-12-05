//! Magnifier loupe: a grid of enlarged pixels next to the cursor.
use super::{painter::Painter, widgets::SMALL};

use stilra_ui::{Rect, Rgba};

/// Source pixels shown per side; odd so one pixel sits in the middle.
pub const CELLS: i32 = 11;

/// Screen pixels per source pixel.
const CELL: i32 = 10;

/// Distance between cursor and loupe.
const GAP: i32 = 22;

const READOUT_HEIGHT: i32 = 26;
const READOUT_GAP: i32 = 6;
const RADIUS: i32 = 10;

/// Loupe and readout size.
fn size() -> (i32, i32) {
    (CELLS * CELL, CELLS * CELL + READOUT_GAP + READOUT_HEIGHT)
}

/// Top-left of the loupe: below right of `cursor`, flipped to stay in `bounds`.
pub fn place(cursor: (i32, i32), bounds: (i32, i32)) -> (i32, i32) {
    let (width, height) = size();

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

impl Painter<'_> {
    /// Draws `grid` (`CELLS` x `CELLS` colors, row-major) with its center
    /// pixel outlined, and `readout` in a chip below next to a swatch of
    /// `swatch`.
    pub fn loupe(&mut self, at: (i32, i32), grid: &[Rgba], readout: &str, swatch: Rgba) {
        let (width, _) = size();
        let frame = Rect::new(at.0, at.1, width, width);
        let backing = Rect::new(frame.x - 2, frame.y - 2, width + 4, width + 4);
        let theme = self.theme;

        self.fill(backing, RADIUS, theme.popover);

        for (index, color) in grid.iter().enumerate() {
            let column = index as i32 % CELLS;
            let row = index as i32 / CELLS;
            let cell = Rect::new(frame.x + column * CELL, frame.y + row * CELL, CELL, CELL);

            self.fill(cell, 0, *color);
        }

        let middle = Rect::new(
            frame.x + CELLS / 2 * CELL,
            frame.y + CELLS / 2 * CELL,
            CELL,
            CELL,
        );
        let outer = Rect::new(middle.x - 1, middle.y - 1, CELL + 2, CELL + 2);

        self.ring(outer, 0, 1, Rgba::opaque(0, 0, 0));
        self.ring(middle, 0, 1, Rgba::opaque(255, 255, 255));
        self.ring(backing, RADIUS, 2, theme.border);

        let chip = Rect::new(
            frame.x,
            frame.y + width + READOUT_GAP,
            width,
            READOUT_HEIGHT,
        );

        self.fill(chip, READOUT_HEIGHT / 2, theme.popover);
        self.ring(chip, READOUT_HEIGHT / 2, 1, theme.border);
        self.fill(Rect::new(chip.x + 8, chip.y + 6, 14, 14), 7, swatch);
        self.label_centered(readout, SMALL, chip, theme.text1);
    }
}
