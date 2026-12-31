use crate::{Brush, Rect, Rgba, text::Style};

use super::Badge;

const FIXED_OUTLINE_INSET: i32 = 4;
const OUTLINE_WIDTH: i32 = 2;
/// Handles, rings and the fixed outline stay this close to the edges of the area.
const EDGE: i32 = 8;

/// Selection outline with optional resize handles and a source-pixel readout.
///
/// ```ignore
/// CropFrame::new(bounds, area).resizable(true).readout(pixels, None).paint(brush);
/// ```
pub struct CropFrame<'a> {
    bounds: Rect,
    area: Rect,
    resizable: bool,
    fixed_target: bool,
    readout: Option<(Rect, Option<&'a str>)>,
    readout_obstruction: Option<Rect>,
    mark: Option<Rect>,
    thirds: bool,
    color: Option<Rgba>,
}

impl<'a> CropFrame<'a> {
    pub fn new(bounds: Rect, area: Rect) -> Self {
        Self {
            bounds,
            area,
            resizable: false,
            fixed_target: false,
            readout: None,
            readout_obstruction: None,
            mark: None,
            thirds: false,
            color: None,
        }
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Keep a fixed target's outline clear of the output edges.
    pub fn fixed_target(mut self, fixed: bool) -> Self {
        self.fixed_target = fixed;
        self
    }

    pub fn readout(mut self, pixels: Rect, source: Option<&'a str>) -> Self {
        self.readout = Some((pixels, source));
        self
    }

    /// Keep the readout clear of neighboring controls when choosing a position.
    pub fn avoid_for_readout(mut self, obstruction: Rect) -> Self {
        self.readout_obstruction = Some(obstruction);
        self
    }

    /// Add the outline of an annotation within the crop.
    pub fn mark(mut self, mark: Option<Rect>) -> Self {
        self.mark = mark;
        self
    }

    /// Rule-of-thirds guides inside the outline, for a drag in progress.
    pub fn thirds(mut self, thirds: bool) -> Self {
        self.thirds = thirds;
        self
    }

    /// Draw outline, handles and readout in `color` instead of the accent
    /// (a selection that is too small).
    pub fn color(mut self, color: Option<Rgba>) -> Self {
        self.color = color;
        self
    }

    /// Logical rectangles that hold everything `paint` draws, unless guides or a mark are
    /// on: the four edges, then the readout. A caller restores them before the next paint.
    pub fn extents(&self) -> [Rect; 5] {
        debug_assert!(!self.thirds && self.mark.is_none());
        let outer = self.area.inset(-EDGE);
        let depth = (2 * EDGE).min(outer.height);
        let side = (2 * EDGE).min(outer.width);
        let readout = self.readout.map_or_else(Rect::default, |(_, source)| {
            self.readout_area(source.is_some()).inset(-EDGE)
        });

        [
            Rect::new(outer.x, outer.y, outer.width, depth),
            Rect::new(outer.x, outer.bottom() - depth, outer.width, depth),
            Rect::new(outer.x, outer.y, side, outer.height),
            Rect::new(outer.right() - side, outer.y, side, outer.height),
            readout,
        ]
    }

    pub fn paint(self, brush: &mut Brush) {
        let accent = self.color.unwrap_or(brush.theme.accent);

        if self.fixed_target {
            self.paint_fixed_outline(brush);
        } else {
            brush.painter.ring(self.area, 0, OUTLINE_WIDTH, accent);

            if self.thirds {
                self.paint_thirds(brush);
            }

            if self.resizable {
                self.paint_handles(brush, accent);
            }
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

    fn paint_fixed_outline(&self, brush: &mut Brush) {
        let scale = brush.painter.scale();
        let width = scale.physical(OUTLINE_WIDTH).max(1);
        let rect = self.area.intersection(self.bounds).scaled(scale);
        let inset = scale.physical(FIXED_OUTLINE_INSET);
        let outline = rect.inset(inset);

        if outline.width <= 2 * width || outline.height <= 2 * width {
            return;
        }

        // Cover the narrow strip outside the capture outline so the backdrop's
        // window focus border cannot run alongside it.
        let surround = Brush::solid_window_color(brush.theme, false);

        for band in [
            Rect::new(rect.x, rect.y, rect.width, inset),
            Rect::new(rect.x, outline.bottom(), rect.width, inset),
            Rect::new(rect.x, outline.y, inset, outline.height),
            Rect::new(outline.right(), outline.y, inset, outline.height),
        ] {
            brush.painter.fill_pixels(band, 0, surround);
        }
        brush
            .painter
            .ring_pixels(outline, 0, width, brush.theme.accent);
    }

    fn paint_thirds(&self, brush: &mut Brush) {
        let rect = self.area;
        let guide = brush.theme.region_guides;

        for third in 1..3 {
            let x = rect.x + rect.width * third / 3;
            let y = rect.y + rect.height * third / 3;

            brush
                .painter
                .line(Rect::new(x, rect.y, 1, rect.height), guide);
            brush
                .painter
                .line(Rect::new(rect.x, y, rect.width, 1), guide);
        }
    }

    fn paint_handles(&self, brush: &mut Brush, accent: Rgba) {
        let rect = self.area;
        let (middle_x, middle_y) = rect.center();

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
        use std::io::Write;
        let mut buf = [0u8; 64];
        let mut cursor = std::io::Cursor::new(&mut buf[..]);
        let written = match source {
            Some(name) => write!(cursor, "{name} · {} × {}", pixels.width, pixels.height),
            None => write!(cursor, "{} × {}", pixels.width, pixels.height),
        };
        let overflow;
        let label = if written.is_ok() {
            let len = cursor.position() as usize;
            std::str::from_utf8(&buf[..len]).unwrap_or("")
        } else {
            overflow = match source {
                Some(name) => format!("{name} · {} × {}", pixels.width, pixels.height),
                None => format!("{} × {}", pixels.width, pixels.height),
            };
            overflow.as_str()
        };

        let badge = Badge::new(self.readout_area(source.is_some()), label)
            .glass()
            .radius(5)
            .style(Style::mono(12));

        match self.color {
            Some(color) => badge.ink(color).paint(brush),
            None => badge.paint(brush),
        }
    }

    fn readout_area(&self, named: bool) -> Rect {
        let bounds = self.bounds;
        let width = if named { 174 } else { 110 };
        let height = 24.min(bounds.height);
        let width = width.min(bounds.width);
        let gap = 8;
        let x = self.area.x.clamp(bounds.x, bounds.right() - width);
        let y = self.area.y.clamp(bounds.y, bounds.bottom() - height);
        [
            Rect::new(x, self.area.y - height - gap, width, height),
            Rect::new(x, self.area.bottom() + gap, width, height),
            Rect::new(self.area.right() + gap, y, width, height),
            Rect::new(self.area.x - width - gap, y, width, height),
        ]
        .into_iter()
        .find(|candidate| {
            candidate.intersection(bounds) == *candidate
                && self
                    .readout_obstruction
                    .is_none_or(|area| candidate.intersection(area).is_empty())
        })
        .unwrap_or_else(|| {
            let top = bounds.y + 48;

            let x = if self.fixed_target {
                let offset = FIXED_OUTLINE_INSET + OUTLINE_WIDTH + gap;
                x.max(bounds.x + offset).min(bounds.right() - width)
            } else {
                x
            };
            Rect::new(x, top.min(bounds.bottom() - height), width, height)
        })
    }
}
