use crate::{Brush, IconKind, Rect, Rgba, text::Style};

/// One icon and percentage for a compact status badge. A missing value shows a dash.
/// ```
/// use stilra_ui_controls::{IconKind, widgets::Reading};
/// let cpu = Reading::new(IconKind::Processor, 181, Some(24));
/// ```
#[derive(Clone, Copy)]
pub struct Reading {
    icon: IconKind,
    slot: usize,
    percent: Option<u8>,
    ink: Option<Rgba>,
}

impl Reading {
    pub fn new(icon: IconKind, slot: usize, percent: Option<u8>) -> Self {
        Self {
            icon,
            slot,
            percent,
            ink: None,
        }
    }

    pub fn tint(mut self, ink: Rgba) -> Self {
        self.ink = Some(ink);
        self
    }

    /// Icon-only status in a fixed cell. Brightness fills from the leading
    /// edge, and an external battery uses the detail ink for its plug.
    pub fn paint_icon(self, painter: &mut crate::Painter, area: Rect, size: i32, inks: [Rgba; 2]) {
        let [ink, detail] = inks;
        let ink = self.ink.unwrap_or(ink);
        let clip = painter.clip();
        if self.icon == IconKind::Brightness
            && let Some(percent) = self.percent
        {
            let glyph = area.place(size, size, 0.5, 0.5);
            let reading = Rect::new(
                glyph.x,
                area.y,
                size * i32::from(percent.min(100)) / 100,
                area.height,
            );
            let dim = Rgba {
                alpha: ink.alpha / 3,
                ..ink
            };
            painter.glyph(self.slot, self.icon, area, size, dim);
            painter.set_clip(clip.intersection(reading));
            painter.glyph(self.slot, self.icon, area, size, ink);
            painter.set_clip(clip);
        } else if matches!(self.icon, IconKind::BatteryExternal { .. }) {
            // Reserve the centre of the battery for the plug.
            let x = area.center().0;
            for (left, right) in [(clip.x, x - 4), (x + 4, clip.right())] {
                painter.set_clip(clip.intersection(Rect::from_edges(
                    left,
                    clip.y,
                    right,
                    clip.bottom(),
                )));
                painter.glyph(self.slot, self.icon, area, size, ink);
            }
            painter.set_clip(clip);
            painter.glyph(self.slot, IconKind::Plug, area, size - 4, detail);
        } else {
            painter.glyph(self.slot, self.icon, area, size, ink);
        }
    }

    fn label(self, storage: &mut [u8; 5]) -> &str {
        let Some(percent) = self.percent else {
            return "—";
        };

        let percent = percent.min(100);
        *storage = [
            b'0' + percent / 100,
            b'0' + percent / 10 % 10,
            b'0' + percent % 10,
            b' ',
            b'%',
        ];
        let start = usize::from(percent < 100) + usize::from(percent < 10);

        std::str::from_utf8(&storage[start..]).expect("ASCII digits")
    }
}

/// Paint a single themed capsule with compact, tabular, icon/value readings.
/// The returned flag is false if there was no room for the badge.
/// ```ignore
/// paint_readings(brush, header, [Some(Reading::new(IconKind::Processor, 181, Some(24)))]);
/// ```
pub fn paint_readings<const N: usize>(
    brush: &mut Brush,
    area: Rect,
    readings: [Option<Reading>; N],
) -> bool {
    const STYLE: Style = super::SettingsTile::TITLE;
    const INSET: i32 = 12;
    const GROUP_GAP: i32 = 12;
    const ICON_GAP: i32 = 4;
    const ICON_SIZE: i32 = 16;
    // Measure optical spacing without the faintest antialias fringe.
    const INK: u8 = 96;

    if area.is_empty() {
        return false;
    }

    let scale = brush.painter.scale();
    let bounds = area.scaled(scale);
    let icon_size = scale.physical(ICON_SIZE.min(area.height)).max(1);
    let icon_y = bounds.y + (bounds.height - icon_size) / 2;
    let font = STYLE.scaled(scale).px.min(bounds.height);
    let text_y = bounds.y + (bounds.height + font * 3 / 4) / 2 - font;
    let mut x = bounds.x + scale.physical(INSET);
    let mut positions = [(0, 0); N];
    let inset_end = x;

    for (reading, (icon_x, text_x)) in readings.iter().zip(&mut positions) {
        let Some(reading) = reading else { continue };
        let span = brush
            .painter
            .glyph_ink_span(reading.slot, reading.icon, icon_size as u32, INK);
        let mut storage = [0; 5];
        let label = reading.label(&mut storage);
        let Some(label) = brush.text.label(label, STYLE, area.height, scale) else {
            return false;
        };

        let Some(ink) = label.horizontal_ink(INK) else {
            return false;
        };

        *icon_x = x - span.start;
        // Keep the text origin stable and exclude the mask's one-pixel margin.
        *text_x = x + (span.end - span.start) + scale.physical(ICON_GAP) - 1;
        x = *text_x + ink.end + scale.physical(GROUP_GAP);
    }

    let right = x - scale.physical(GROUP_GAP) + scale.physical(INSET);

    if x == inset_end || right > bounds.right() {
        return false;
    }

    let capsule = Rect::new(bounds.x, bounds.y, right - bounds.x, bounds.height);
    brush
        .painter
        .fill_pixels(capsule, bounds.height / 2, brush.theme.card);

    for (reading, (icon_x, text_x)) in readings.into_iter().zip(positions) {
        let Some(reading) = reading else { continue };
        let ink = reading.ink.unwrap_or(brush.theme.text1);
        let square = Rect::new(icon_x, icon_y, icon_size, icon_size);
        brush
            .painter
            .glyph_pixels(reading.slot, reading.icon, square, ink);
        let mut storage = [0; 5];

        let text = reading.label(&mut storage);

        if let Some(label) = brush.text.label(text, STYLE, area.height, scale) {
            label.draw_pixels(&mut brush.painter.canvas, text_x, text_y, ink);
        }
    }

    true
}
