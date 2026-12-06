use crate::{Rect, Rgba, text::Style};

use super::Brush;

/// Frame-sampled press and release for a selectable item.
///
/// ```
/// use stilra_ui::widgets::ItemClick;
/// let mut click = ItemClick::press(false);
/// click.release(10_000_000);
/// assert!(click.released());
/// ```
#[derive(Clone, Copy)]
pub struct ItemClick {
    release: Option<u64>,
    fade: bool,
}

impl ItemClick {
    const RELEASE_NS: u64 = 150_000_000;

    pub fn press(already_selected: bool) -> Self {
        Self {
            release: None,
            fade: !already_selected,
        }
    }

    pub fn release(&mut self, now: u64) {
        self.release.get_or_insert(now);
    }

    pub fn released(self) -> bool {
        self.release.is_some()
    }

    pub fn finished(self, now: u64) -> bool {
        self.release
            .is_some_and(|start| now.saturating_sub(start) >= Self::RELEASE_NS)
    }
}

/// The current appearance of an item, shared by grid and details views.
///
/// ```
/// use stilra_ui::widgets::ItemSelection;
/// let selected = ItemSelection::new(true, None, 0);
/// ```
#[derive(Clone, Copy)]
pub struct ItemSelection {
    opacity: f32,
    scale: f32,
}

impl ItemSelection {
    pub fn new(selected: bool, click: Option<ItemClick>, now: u64) -> Self {
        let progress = click.map_or(1.0, |click| {
            click.release.map_or(0.0, |start| {
                (now.saturating_sub(start) as f32 / ItemClick::RELEASE_NS as f32).min(1.0)
            })
        });
        let eased = 1.0 - (1.0 - progress).powi(2);

        let opacity = if selected {
            if click.is_some_and(|click| click.fade) {
                eased
            } else {
                1.0
            }
        } else {
            0.0
        };

        Self {
            opacity,
            scale: 0.93 + 0.07 * eased,
        }
    }

    pub(super) fn artwork(self, brush: &mut Brush, area: Rect, hovered: bool) -> Rect {
        let artwork = area.place(self.scaled(area.width), self.scaled(area.height), 0.5, 0.5);

        if self.opacity > 0.0 || hovered {
            let tint = if self.opacity > 0.0 {
                fade(brush.theme.highlight, self.opacity)
            } else {
                brush.theme.hover
            };
            brush.painter.fill(artwork.inset(-4), 8, tint);
        }

        artwork
    }

    pub(super) fn scaled(self, size: i32) -> i32 {
        (size as f32 * self.scale).round() as i32
    }

    pub(super) fn filename(self, brush: &mut Brush, name: &str, area: Rect) {
        let height = area.height / 2;
        let first = Rect::new(area.x + 5, area.y, (area.width - 10).max(0), height);
        let end = brush
            .text
            .line_end(name, Style::new(13, 500), first, brush.painter.scale());
        self.label(brush, name[..end].trim_end(), first, true);

        if end < name.len() {
            self.label(
                brush,
                name[end..].trim_start(),
                first.offset(0, height),
                true,
            );
        }
    }

    pub(super) fn label(self, brush: &mut Brush, value: &str, area: Rect, centered: bool) {
        let style = if centered {
            Style::new(13, 500)
        } else {
            Style::new(13, 400)
        };
        let scale = brush.painter.scale();
        let Some(label) = brush.text.ellipsized(value, style, area, scale) else {
            return;
        };

        let width = scale.logical_ceil(label.width()).min(area.width);
        let text = area.place(width, area.height, if centered { 0.5 } else { 0.0 }, 0.5);
        let ink = brush.theme.text1.lerp(brush.theme.ink, self.opacity);

        if self.opacity > 0.0 {
            let pill = text.place(width + 10, text.height.min(18), 0.5, 0.5);
            brush
                .painter
                .fill(pill, 8, fade(brush.theme.accent, self.opacity));
        }

        label.draw(&mut brush.painter.canvas, text, ink, scale);
    }
}

fn fade(color: Rgba, opacity: f32) -> Rgba {
    Rgba {
        alpha: (f32::from(color.alpha) * opacity).round() as u8,
        ..color
    }
}
