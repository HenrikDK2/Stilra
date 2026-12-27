use crate::{Brush, Rect};

/// Miniature workspace with window outlines in normalized coordinates.
///
/// ```ignore
/// WorkspacePreview::new(area).paint(brush, &[Rect::new(0, 0, 32768, 65535)]);
/// ```
pub struct WorkspacePreview {
    area: Rect,
}

impl WorkspacePreview {
    pub fn new(area: Rect) -> Self {
        Self { area }
    }

    /// Window edges are expressed over a 0 to 65535 span in each axis.
    pub fn paint(self, brush: &mut Brush, windows: &[Rect]) {
        let area = self.area;
        let theme = brush.theme;
        brush.painter.fill(area, 4, theme.card);

        for window in windows {
            let tile = Rect::new(
                area.x + window.x * area.width / 65535,
                area.y + window.y * area.height / 65535,
                (window.width * area.width / 65535).max(1),
                (window.height * area.height / 65535).max(1),
            );
            brush.painter.ring(tile, 2, 1, theme.accent_text);
        }
    }
}
