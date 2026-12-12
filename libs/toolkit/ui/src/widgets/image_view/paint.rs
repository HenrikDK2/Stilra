use crate::{
    IconKind, Rect, Rgba, image_bounds,
    interact::State,
    text::Style,
    widgets::{Brush, Button, Modal},
};

use super::{Control, Frame, Heading, ImageView, TransitionStyle};

const STAGE: Rgba = Rgba::new(24, 24, 24, 255);

/// Geometry shared by viewer painting and input.
///
/// ```
/// use stilra_ui::{Rect, widgets::ImageLayout};
/// let layout = ImageLayout::new(Rect::new(0, 0, 920, 688), true);
/// ```
pub struct Layout {
    outer: Rect,
    pub(super) card: Rect,
    stage: Rect,
    pub(super) buttons: [(Control, Rect); 4],
    pub(super) standalone: bool,
}

impl Layout {
    pub fn new(outer: Rect, standalone: bool) -> Self {
        let card = if standalone {
            outer
        } else {
            outer.place(
                (outer.width - 64).clamp(1, 920),
                (outer.height - 60).clamp(1, 688),
                0.5,
                0.5,
            )
        };
        let center = card.x + card.width / 2;
        let buttons = [
            (Control::Open, Rect::new(card.x + 8, card.y + 6, 36, 36)),
            (
                Control::Close,
                Rect::new(card.right() - 44, card.y + 6, 36, 36),
            ),
            (
                Control::Previous,
                Rect::new(center - 64, card.bottom() - 42, 36, 36),
            ),
            (
                Control::Next,
                Rect::new(center + 28, card.bottom() - 42, 36, 36),
            ),
        ];
        let inset = (card.width / 8).min(48);
        let stage = Rect::from_edges(
            card.x + inset,
            card.y + 48,
            card.right() - inset,
            card.bottom() - 48,
        );

        Self {
            outer,
            card,
            stage,
            buttons,
            standalone,
        }
    }

    pub(super) fn available(&self, view: &ImageView, control: Control) -> bool {
        match control {
            Control::Open => self.standalone,
            Control::Close => true,
            Control::Previous | Control::Next => view.step_target(control, 1).is_some(),
        }
    }
}

impl ImageView {
    /// Draw at monotonic time `now`, which times any running transition.
    pub fn paint(&self, brush: &mut Brush, layout: &Layout, now: u64) {
        let exit = self.exit_progress(now);
        let shifted;

        if !layout.standalone {
            let mut scrim = brush.theme.overlay_scrim;
            scrim.alpha = (f64::from(scrim.alpha) * (1.0 - exit)).round() as u8;
            brush.painter.fill(layout.outer, 0, scrim);
        }

        // Translate the whole card. Its stage and both fitted images keep their size.
        let layout = if exit > 0.0 {
            let distance = layout.outer.bottom() - layout.card.y;
            let dy = (f64::from(distance) * exit * exit).round() as i32;
            shifted = Layout::new(layout.outer.offset(0, dy), false);
            &shifted
        } else {
            layout
        };
        let card = layout.card;

        Modal::at(card, 1).paint_card(brush);
        brush.painter.fill(layout.stage, 0, STAGE);

        self.paint_images(brush, layout.stage, now);

        let name = self
            .paths
            .get(self.selected)
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy());
        let title = Rect::new(card.x + 52, card.y + 6, (card.width - 104).max(0), 36);
        brush.label_ellipsized(
            name.as_deref().unwrap_or("Image Viewer"),
            Style::new(14, 550),
            title,
            brush.theme.text1,
        );
        let count = Rect::new(card.x + card.width / 2 - 28, card.bottom() - 42, 56, 36);

        if !self.paths.is_empty() {
            brush.label(
                &format!("{} / {}", self.selected + 1, self.paths.len()),
                Style::new(12, 450),
                count,
                brush.theme.text2,
            );
        }

        if self.failed || (self.base.is_none() && self.request.is_some()) {
            let label = if self.failed {
                "This image could not be opened"
            } else {
                "Loading image…"
            };
            let area = layout.stage.place(
                (layout.stage.width - 16).clamp(1, 288),
                36,
                0.5,
                if self.base.is_some() { 1.0 } else { 0.5 },
            );
            let (fill, border) = (brush.theme.popover, brush.theme.border);
            brush.frame(area, 8, fill, Some(border));
            brush.label(label, Modal::BODY, area, brush.theme.text1);
        }

        for (control, area) in layout.buttons {
            if control == Control::Open && !layout.standalone {
                continue;
            }

            let icon = match control {
                Control::Open => IconKind::Folder,
                Control::Close => IconKind::Close,
                Control::Previous => IconKind::ChevronLeft,
                Control::Next => IconKind::ChevronRight,
            };

            Button::glyph(area, icon, 0, 18).paint(
                brush,
                State {
                    hover: self.pointer.is_some_and(|(x, y)| area.contains(x, y)),
                    focus: self.focus == Some(control),
                    disabled: !layout.available(self, control),
                    ..State::default()
                },
            );
        }
    }
}

impl ImageView {
    /// Draw the settled image and any incoming one inside `stage`; nothing leaves it.
    fn paint_images(&self, brush: &mut Brush, stage: Rect, now: u64) {
        let Some(motion) = &self.motion else {
            if let Some(frame) = &self.base {
                paint_frame(brush, stage, frame, 255);
            }

            return;
        };

        if self.settings.style != TransitionStyle::Slide {
            if let Some(frame) = &self.base {
                paint_frame(brush, stage, frame, 255);
            }

            let alpha = (motion.amount(now) * 255.0).round() as u8;
            paint_frame(brush, stage, &motion.frame, alpha);
            return;
        }

        let travelled = (motion.eased(now) * f64::from(stage.width)).round() as i32;

        let sign = if motion.heading == Heading::Next {
            1
        } else {
            -1
        };
        let outer = brush.painter.clip();
        brush.painter.set_clip(outer.intersection(stage));

        if let Some(frame) = &self.base {
            let outgoing = Rect::new(
                stage.x - sign * travelled,
                stage.y,
                stage.width,
                stage.height,
            );
            paint_frame(brush, outgoing, frame, 255);
        }

        let incoming = Rect::new(
            stage.x + sign * (stage.width - travelled),
            stage.y,
            stage.width,
            stage.height,
        );
        paint_frame(brush, incoming, &motion.frame, 255);
        brush.painter.set_clip(outer);
    }
}

fn paint_frame(brush: &mut Brush, stage: Rect, frame: &Frame, alpha: u8) {
    let size = (frame.image.width, frame.image.height);
    let image = image_bounds(stage, size);
    let outside = [
        Rect::from_edges(stage.x, stage.y, stage.right(), image.y),
        Rect::from_edges(stage.x, image.bottom(), stage.right(), stage.bottom()),
        Rect::from_edges(stage.x, image.y, image.x, image.bottom()),
        Rect::from_edges(image.right(), image.y, stage.right(), image.bottom()),
    ];

    for band in outside {
        brush.painter.fill(band, 0, Rgba { alpha, ..STAGE });
    }

    brush
        .painter
        .image_opacity(image, size, &frame.image.pixels, alpha);
}
