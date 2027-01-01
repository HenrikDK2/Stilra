#[cfg(feature = "icons")]
use crate::icon as stilra_icons;
use crate::{Brush, IconKind, Painter, Rect, Rgba, text::Style};

/// A compact status label, count or fallback initial.
///
/// ```ignore
/// Badge::new(area, "3").paint(brush);
/// Badge::status(area, "Copying…").paint(brush);
/// Badge::new(area, "Ready").glass().radius(7).paint(brush);
/// ```
#[derive(Clone, Copy)]
pub struct Badge<'a> {
    area: Rect,
    text: &'a str,
    style: Style,
    radius: i32,
    ink: Option<Rgba>,
    surface: Surface,
    caption: bool,
    leading: Option<(IconKind, usize)>,
}

#[derive(Clone, Copy)]
enum Surface {
    Theme,
    Status,
    Solid(Rgba),
    Outline(Rgba),
    Glass,
}

impl<'a> Badge<'a> {
    /// Logical side of the artwork [`Badge::application`] draws in `tile`.
    #[cfg(feature = "icons")]
    pub fn application_side(tile: Rect) -> i32 {
        (tile.width.min(tile.height) - 12).clamp(1, 32)
    }

    /// A dock tile's themed artwork or an outlined initial. While launching an
    /// AppImage, show its cached icon or the executable symbol in the same slot.
    #[cfg(feature = "icons")]
    pub fn application(
        brush: &mut Brush,
        tile: Rect,
        icons: &mut stilra_icons::Icons,
        (app_id, image): (&str, Option<&std::path::Path>),
        slot: usize,
        ink: Rgba,
    ) {
        let side = Self::application_side(tile);
        let badge = tile.place(side, side, 0.5, 0.5);
        if let Some(path) = image {
            if let Some(icon) = icons.app_image(path) {
                brush.painter.pixel_icon(icon, badge);
            } else {
                brush
                    .painter
                    .glyph(slot, IconKind::Executable, badge, 24, ink);
            }
        } else if !brush.painter.app_icon(icons, app_id, tile, side) {
            let initial = app_id
                .chars()
                .next()
                .map(|letter| letter.to_uppercase().collect::<String>())
                .unwrap_or_default();
            Badge::new(badge, &initial)
                .outline(ink)
                .style(Style::mono(12).with_weight(600))
                .paint(brush);
        }
    }

    /// Paint an attention dot against the top-right corner of a tile.
    pub fn attention(painter: &mut Painter, tile: Rect, ink: Rgba) {
        painter.fill(Rect::new(tile.right() - 6, tile.y + 2, 5, 5), 3, ink);
    }

    /// Fade a tile whose app cannot start, toward the glass it sits on.
    pub fn dim(painter: &mut Painter, tile: Rect, radius: i32, glass: Rgba) {
        let veil = Rgba::new(glass.red, glass.green, glass.blue, 170);
        painter.fill(tile, radius, veil);
    }

    /// Paint a solid status dot filling `area`.
    pub fn dot(painter: &mut Painter, area: Rect, ink: Rgba) {
        painter.fill(area, area.width / 2, ink);
    }

    pub fn new(area: Rect, text: &'a str) -> Self {
        Self {
            area,
            text,
            style: Style::new(12, 550),
            radius: area.height / 2,
            ink: None,
            surface: Surface::Theme,
            caption: false,
            leading: None,
        }
    }

    /// Compact status text with a soft accent background.
    pub fn status(area: Rect, text: &'a str) -> Self {
        Self {
            surface: Surface::Status,
            ..Self::new(area, text).radius(8).caption()
        }
    }

    pub fn style(mut self, style: impl Into<Style>) -> Self {
        self.style = style.into();
        self
    }

    pub fn radius(mut self, radius: i32) -> Self {
        self.radius = radius;
        self
    }

    pub fn tint(mut self, fill: Rgba, ink: Rgba) -> Self {
        self.surface = Surface::Solid(fill);
        self.ink = Some(ink);

        self
    }

    pub fn outline(mut self, ink: Rgba) -> Self {
        self.surface = Surface::Outline(ink);
        self.ink = Some(ink);

        self
    }

    /// Override the label color.
    pub fn ink(mut self, ink: Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    pub fn glass(mut self) -> Self {
        self.surface = Surface::Glass;
        self.ink = None;

        self
    }

    /// Use natural-size caption metrics instead of fitting the label's height.
    pub fn caption(mut self) -> Self {
        self.caption = true;
        self
    }

    /// Add a leading status glyph and left-align the label.
    pub fn leading_icon(mut self, icon: IconKind, slot: usize) -> Self {
        self.leading = Some((icon, slot));

        self
    }

    pub fn paint(self, brush: &mut Brush) {
        let theme = brush.theme;
        let area = self.area;
        let radius = self.radius;

        match self.surface {
            Surface::Theme => brush.painter.fill(area, radius, theme.badge),
            Surface::Status => brush.painter.fill(area, radius, theme.soft),
            Surface::Solid(fill) => brush.painter.fill(area, radius, fill),
            Surface::Outline(ink) => brush.painter.ring(area, radius, 1, ink),
            Surface::Glass => brush.popover(area, radius, true),
        }

        let ink = self.ink.unwrap_or(match self.surface {
            Surface::Glass => theme.text1,
            Surface::Status => theme.accent_text,
            _ => theme.ink,
        });

        if let Some((icon, slot)) = self.leading {
            let glyph = Rect::new(area.x + 10, area.y, 20, area.height);
            let label = Rect::new(area.x + 34, area.y, area.width - 40, area.height);

            brush.painter.glyph(slot, icon, glyph, 16, ink);
            brush.label_left(self.text, self.style, label, ink);
        } else if self.caption {
            brush.caption(self.text, self.style, area, ink);
        } else {
            brush.label(self.text, self.style, area, ink);
        }
    }
}
