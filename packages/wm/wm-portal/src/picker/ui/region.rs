//! Scrim, guides, handles and size readout for the region selection.
use super::painter::Painter;
use stilra_raster::Color;
use stilra_ui::{Rect, RegionSelection, Rgba, text::Style};

/// Smallest shareable region edge.
pub const MIN_SIZE: i32 = 64;

const HANDLE: i32 = 10;

/// Writes `rgba` into every pixel of a cleared buffer outside `hole`.
pub fn scrim_outside(pixels: &mut [u32], width: i32, hole: Option<Rect>, rgba: Rgba) {
    let Color(color) = Color::from(rgba);
    let hole = hole.unwrap_or_default();

    for (row, line) in pixels.chunks_exact_mut(width as usize).enumerate() {
        let y = row as i32;

        for (column, pixel) in line.iter_mut().enumerate() {
            if !hole.contains(column as i32, y) {
                *pixel = color;
            }
        }
    }
}

const PILL: Style = Style::new(12, 600);

/// Rule-of-thirds guides while dragging.
const THIRDS: Rgba = Rgba::new(255, 255, 255, 0x55);

impl Painter<'_> {
    /// Border, thirds grid while dragging, handles and the size pill.
    pub fn region(&mut self, tool: &RegionSelection, readout: &str) {
        let Some(rect) = tool.rect() else {
            return;
        };

        let theme = self.theme;

        let color = if tool.too_small(MIN_SIZE) {
            theme.danger
        } else {
            theme.accent
        };

        for edge in [
            Rect::new(rect.x - 1, rect.y - 1, rect.width + 2, 2),
            Rect::new(rect.x - 1, rect.bottom() - 1, rect.width + 2, 2),
            Rect::new(rect.x - 1, rect.y - 1, 2, rect.height + 2),
            Rect::new(rect.right() - 1, rect.y - 1, 2, rect.height + 2),
        ] {
            self.ui.line(edge, color);
        }

        if tool.dragging() {
            for third in 1..3 {
                let x = rect.x + rect.width * third / 3;
                let y = rect.y + rect.height * third / 3;
                let grid = Rect::new(x, rect.y, 1, rect.height);

                self.ui.line(grid, THIRDS);
                self.ui.line(Rect::new(rect.x, y, rect.width, 1), THIRDS);
            }
        }

        for (px, py) in handles(rect) {
            let at = Rect::new(px - HANDLE / 2, py - HANDLE / 2, HANDLE, HANDLE);

            self.fill(at, 3, color);
        }

        self.size_pill(rect, readout, color);
    }

    /// Opaque pill above the rectangle, right-aligned; below when no room.
    fn size_pill(&mut self, rect: Rect, readout: &str, ink: Rgba) {
        let width = self.text.measure(readout, PILL) + 20;
        let height = 24;
        let above = rect.y - height - 8;
        let y = if above >= 0 { above } else { rect.bottom() + 8 };
        let pill = Rect::new(rect.right() - width, y, width, height);

        self.fill(
            pill,
            height / 2,
            Rgba {
                alpha: 255,
                ..self.theme.popover
            },
        );
        self.ring(pill, height / 2, 1, self.theme.border);
        self.label_centered(readout, PILL, pill, ink);
    }
}

fn handles(rect: Rect) -> [(i32, i32); 8] {
    let (cx, cy) = rect.center();

    [
        (rect.x, rect.y),
        (cx, rect.y),
        (rect.right(), rect.y),
        (rect.x, cy),
        (rect.right(), cy),
        (rect.x, rect.bottom()),
        (cx, rect.bottom()),
        (rect.right(), rect.bottom()),
    ]
}
