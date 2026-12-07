use crate::{Painter, Rect, Rgba};

/// Dock running mark with optional minimized and focused states.
///
/// ```ignore
/// DockMark::new(tile, 2).focused(true).paint(painter, ink, detail);
/// ```
pub struct DockMark {
    tile: Rect,
    count: usize,
    minimized: usize,
    focused: bool,
}

impl DockMark {
    pub fn new(tile: Rect, count: usize) -> Self {
        Self {
            tile,
            count,
            minimized: 0,
            focused: false,
        }
    }

    pub fn minimized(mut self, count: usize) -> Self {
        self.minimized = count;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Marks sit against the left edge of the dock surface.
    pub fn paint(self, painter: &mut Painter, ink: Rgba, detail: Rgba) {
        if self.count == 0 {
            return;
        }

        let tile = self.tile;
        let minimized = self.minimized == self.count;
        let height = if self.focused || minimized { 20 } else { 6 };
        let bar = Rect::new(1, tile.y + (tile.height - height) / 2, 3, height);

        if minimized {
            painter.ring(bar, 2, 1, ink);
        } else {
            painter.fill(bar, 2, ink);
        }

        if self.count > 1 {
            let extra = Rect::new(1, tile.y + tile.height / 2 - 9, 3, 4);
            painter.fill(extra, 2, detail);
        }
    }
}
