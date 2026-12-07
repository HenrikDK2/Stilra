use crate::{Brush, Rect, Rgba, text::Style};

use super::Badge;

/// Selection outline with optional resize handles and a source-pixel readout.
///
/// ```ignore
/// CropFrame::new(bounds, area).resizable(true).readout(pixels, None).paint(brush);
/// ```
pub struct CropFrame<'a> {
    bounds: Rect,
    area: Rect,
    resizable: bool,
    readout: Option<(Rect, Option<&'a str>)>,
    mark: Option<Rect>,
}

impl<'a> CropFrame<'a> {
    pub fn new(bounds: Rect, area: Rect) -> Self {
        Self {
            bounds,
            area,
            resizable: false,
            readout: None,
            mark: None,
        }
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    pub fn readout(mut self, pixels: Rect, source: Option<&'a str>) -> Self {
        self.readout = Some((pixels, source));
        self
    }

    /// Add the outline of an annotation within the crop.
    pub fn mark(mut self, mark: Option<Rect>) -> Self {
        self.mark = mark;
        self
    }

    pub fn paint(self, brush: &mut Brush) {
        brush.painter.ring(self.area, 0, 2, brush.theme.accent);

        if self.resizable {
            self.paint_handles(brush);
        }

        if let Some((pixels, source)) = self.readout {
            self.paint_readout(brush, pixels, source);
        }

        if let Some(mark) = self.mark {
            brush
                .painter
                .ring(mark.intersection(self.area), 0, 1, brush.theme.accent);
        }
    }

    fn paint_handles(&self, brush: &mut Brush) {
        let rect = self.area;
        let (middle_x, middle_y) = rect.center();
        let accent = brush.theme.accent;

        for (x, y) in [
            (rect.x, rect.y),
            (middle_x, rect.y),
            (rect.right(), rect.y),
            (rect.x, middle_y),
            (rect.right(), middle_y),
            (rect.x, rect.bottom()),
            (middle_x, rect.bottom()),
            (rect.right(), rect.bottom()),
        ] {
            let handle = Rect::new(x - 4, y - 4, 8, 8);
            brush.painter.fill(handle, 2, accent);
            brush.painter.ring(handle, 2, 1, Rgba::BLACK);
        }
    }

    fn paint_readout(&self, brush: &mut Brush, pixels: Rect, source: Option<&str>) {
        let dimensions = format!("{} × {}", pixels.width, pixels.height);
        let bounds = self.bounds;

        let (label, width) = match source {
            Some(name) => (format!("{name} · {dimensions}"), 174),
            None => (dimensions, 110),
        };

        let rect = Rect::new(
            self.area.x.clamp(0, (bounds.width - width).max(0)),
            (self.area.y - 27).max(48).min((bounds.height - 24).max(0)),
            width.min(bounds.width),
            24,
        );
        Badge::new(rect, &label)
            .glass()
            .radius(5)
            .style(Style::mono(12))
            .paint(brush);
    }
}
