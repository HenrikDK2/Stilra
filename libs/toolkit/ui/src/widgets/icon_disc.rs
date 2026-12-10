use super::Brush;
use crate::{IconKind, Rect, Rgba};

/// Round icon badge: a filled disc with a centred glyph.
///
/// ```ignore
/// IconDisc::new(area, IconKind::Brightness, 189).paint(brush);
/// IconDisc::new(area, IconKind::Bell, 7).fill(fill).ink(ink).size(20).paint(brush);
/// ```
#[derive(Clone, Copy)]
pub struct IconDisc {
    area: Rect,
    glyph: Option<(IconKind, usize)>,
    size: i32,
    fill: Option<Rgba>,
    ink: Option<Rgba>,
}

impl IconDisc {
    pub fn new(area: Rect, icon: IconKind, slot: usize) -> Self {
        Self {
            area,
            glyph: Some((icon, slot)),
            size: 18,
            fill: None,
            ink: None,
        }
    }

    /// A disc whose content the caller paints on top.
    pub fn blank(area: Rect) -> Self {
        Self {
            glyph: None,
            ..Self::new(area, IconKind::Bell, 0)
        }
    }

    /// Disc colour (theme card by default).
    pub fn fill(mut self, fill: Rgba) -> Self {
        self.fill = Some(fill);
        self
    }

    /// Glyph colour (theme text1 by default).
    pub fn ink(mut self, ink: Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn size(mut self, size: i32) -> Self {
        self.size = size;
        self
    }

    pub fn paint(&self, brush: &mut Brush) {
        let fill = self.fill.unwrap_or(brush.theme.card);
        brush.painter.fill(self.area, self.area.width / 2, fill);

        if let Some((icon, slot)) = self.glyph {
            let ink = self.ink.unwrap_or(brush.theme.text1);
            brush.painter.glyph(slot, icon, self.area, self.size, ink);
        }
    }
}
