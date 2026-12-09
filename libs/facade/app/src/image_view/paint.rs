use crate::{
    overlay::Input,
    ui::{
        Brush, IconKind, Rect, Rgba, image_bounds, interact::State, text::Style, widgets::Button,
    },
    wl::{BUTTON_LEFT, PointerEvent},
};

use stilra_sys::time::monotonic_ns;

use super::{Control, Frame, Heading, ImageLoader, ImageView, TransitionStyle};

const STAGE: Rgba = Rgba::new(24, 24, 24, 255);

/// Geometry shared by viewer painting and input.
///
/// ```
/// use stilra_app::{image_view::Layout, ui::Rect};
/// let layout = Layout::new(Rect::new(0, 0, 920, 688), true);
/// ```
pub struct Layout {
    outer: Rect,
    card: Rect,
    stage: Rect,
    buttons: [(Control, Rect); 4],
    standalone: bool,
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

    fn available(&self, view: &ImageView, control: Control) -> bool {
        match control {
            Control::Open => self.standalone,
            Control::Close => true,
            Control::Previous | Control::Next => view.step_target(control).is_some(),
        }
    }
}

impl ImageView {
    pub fn input(
        &mut self,
        layout: &Layout,
        loader: &mut ImageLoader,
        event: Input,
    ) -> Option<Control> {
        let control = match event {
            Input::Key(event) => match event.sym {
                0xff1b => Some(Control::Close),
                0xff51 | 0xff52 => Some(Control::Previous),
                0xff53 | 0xff54 => Some(Control::Next),
                0xff09 | 0xfe20 => {
                    let mut controls = layout
                        .buttons
                        .iter()
                        .map(|(control, _)| *control)
                        .filter(|&control| layout.available(self, control));
                    self.focus = if event.mods.shift() || event.sym == 0xfe20 {
                        controls
                            .rev()
                            .skip_while(|control| self.focus.is_some_and(|focus| focus != *control))
                            .nth(usize::from(self.focus.is_some()))
                    } else {
                        controls
                            .find(|control| self.focus.is_none_or(|focus| focus == *control))
                            .and_then(|current| {
                                if self.focus.is_some() {
                                    controls.next()
                                } else {
                                    Some(current)
                                }
                            })
                    };
                    None
                }
                0xff0d | 0xff8d | 0x20 => self.focus,
                0x6f if event.mods.ctrl() && layout.standalone => Some(Control::Open),
                _ => None,
            },
            Input::Pointer(PointerEvent::Enter { x, y } | PointerEvent::Move { x, y }) => {
                self.pointer = Some((x as i32, y as i32));
                None
            }
            Input::Pointer(PointerEvent::Leave) => {
                self.pointer = None;
                self.scroll = 0.0;
                None
            }
            Input::Pointer(PointerEvent::Scroll { vertical, .. }) if vertical != 0.0 => {
                if self.scroll.signum() != vertical.signum() {
                    self.scroll = 0.0;
                }

                self.scroll += vertical;

                if self.scroll.abs() >= 10.0 {
                    let control = if self.scroll > 0.0 {
                        Control::Next
                    } else {
                        Control::Previous
                    };
                    self.scroll = 0.0;
                    Some(control)
                } else {
                    None
                }
            }
            Input::Pointer(PointerEvent::Button {
                pressed: true,
                button: BUTTON_LEFT,
                x,
                y,
            }) => {
                self.focus = None;
                layout
                    .buttons
                    .iter()
                    .find(|(_, area)| area.contains(x as i32, y as i32))
                    .map(|(control, _)| *control)
            }
            _ => None,
        };

        let control = control?;

        match control {
            Control::Previous | Control::Next => {
                if let Some(index) = self.step_target(control) {
                    let heading = if control == Control::Next {
                        Heading::Next
                    } else {
                        Heading::Previous
                    };
                    self.select(index, heading, loader);
                }

                None
            }
            Control::Open | Control::Close => layout.available(self, control).then_some(control),
        }
    }

    pub fn paint(&self, brush: &mut Brush, layout: &Layout) {
        let card = layout.card;

        if !layout.standalone {
            brush
                .painter
                .fill(layout.outer, 0, brush.theme.overlay_scrim);
        }

        brush.painter.fill(card, 12, brush.theme.popover);
        brush.painter.ring(card, 12, 1, brush.theme.border);
        brush.painter.fill(layout.stage, 0, STAGE);

        self.paint_images(brush, layout.stage);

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
            brush.painter.fill(area, 8, brush.theme.popover);
            brush.label(label, Style::new(13, 500), area, brush.theme.text1);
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
    fn paint_images(&self, brush: &mut Brush, stage: Rect) {
        let Some(motion) = &self.motion else {
            if let Some(frame) = &self.base {
                paint_frame(brush, stage, frame, 255);
            }

            return;
        };

        let now = monotonic_ns();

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
        brush.painter.set_clip(stage);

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
