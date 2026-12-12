use crate::{Rect, Rgba, text::Style};

use super::Brush;

/// Frame-sampled press and release for a selectable item.
///
/// ```text
/// use stilra_ui::widgets::ItemClick;
/// let mut click = ItemClick::press(false);
/// click.release(10_000_000);
/// assert!(click.released());
/// ```
#[derive(Clone, Copy)]
pub struct ItemClick {
    released_monotonic_ns: Option<u64>,
    fade: bool,
    instant: bool,
}

impl ItemClick {
    /// Shared duration of item selection transitions.
    pub const RELEASE_NS: u64 = 150_000_000;

    pub fn press(already_selected: bool) -> Self {
        Self {
            released_monotonic_ns: None,
            fade: !already_selected,
            instant: false,
        }
    }

    /// Keep a visible held state without animating or scaling the item.
    pub fn press_without_motion() -> Self {
        Self {
            released_monotonic_ns: None,
            fade: false,
            instant: true,
        }
    }

    pub fn release(&mut self, monotonic_ns: u64) {
        self.released_monotonic_ns.get_or_insert(monotonic_ns);
    }

    pub fn released(self) -> bool {
        self.released_monotonic_ns.is_some()
    }

    pub fn without_motion(self) -> bool {
        self.instant
    }

    pub fn finished(self, monotonic_ns: u64) -> bool {
        self.release_elapsed_ns(monotonic_ns)
            .is_some_and(|elapsed_ns| elapsed_ns >= Self::RELEASE_NS)
    }

    fn release_elapsed_ns(self, monotonic_ns: u64) -> Option<u64> {
        self.released_monotonic_ns
            .map(|release| monotonic_ns.saturating_sub(release))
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
    selected: bool,
    opacity: f32,
    scale: f32,
    pressed: bool,
}

impl ItemSelection {
    pub(super) const ARTWORK_PADDING: i32 = 4;

    pub fn new(selected: bool, click: Option<ItemClick>, monotonic_ns: u64) -> Self {
        let progress = click.filter(|click| !click.instant).map_or(1.0, |click| {
            click
                .release_elapsed_ns(monotonic_ns)
                .map_or(0.0, |elapsed_ns| {
                    (elapsed_ns as f32 / ItemClick::RELEASE_NS as f32).min(1.0)
                })
        });
        Self::with_progress(
            selected,
            1.0 - (1.0 - progress).powi(2),
            click.is_some_and(|click| click.fade),
            click.is_some_and(|click| click.instant && !click.released()),
        )
    }

    /// Apply externally paced progress, where 1 is the settled appearance.
    pub fn appearing(selected: bool, progress: f32) -> Self {
        Self::with_progress(selected, progress.clamp(0.0, 1.0), true, false)
    }

    fn with_progress(selected: bool, progress: f32, fade: bool, pressed: bool) -> Self {
        let opacity = if selected {
            if fade { progress } else { 1.0 }
        } else {
            0.0
        };

        Self {
            selected,
            opacity,
            scale: 0.93 + 0.07 * progress,
            pressed,
        }
    }

    pub(super) fn artwork(self, brush: &mut Brush, area: Rect, hovered: bool) -> Rect {
        let artwork = self.scaled_artwork(area);

        if self.opacity > 0.0 || hovered || self.pressed {
            let backing = artwork.inset(-Self::ARTWORK_PADDING);

            let tint = if self.opacity > 0.0 {
                fade(brush.theme.highlight, self.opacity)
            } else {
                brush.theme.hover
            };
            brush.painter.fill(backing, 8, tint);

            if self.pressed {
                brush.tint(backing, 8, brush.theme.text1, 0.12);
            }
        }

        artwork
    }

    pub(super) fn opacity(self) -> f32 {
        self.opacity
    }

    pub(super) fn selected(self) -> bool {
        self.selected
    }

    pub(super) fn paint_row(self, brush: &mut Brush, area: Rect, radius: i32) {
        if self.opacity > 0.0 {
            brush
                .painter
                .fill(area, radius, fade(brush.theme.soft, self.opacity));
        }

        if self.pressed {
            brush.tint(area, radius, brush.theme.text1, 0.12);
        }
    }

    pub(super) fn scaled_artwork(self, area: Rect) -> Rect {
        area.place(self.scaled(area.width), self.scaled(area.height), 0.5, 0.5)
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
        self.label(brush, name[..end].trim_end(), first);

        if end < name.len() {
            self.label(brush, name[end..].trim_start(), first.offset(0, height));
        }
    }

    fn label(self, brush: &mut Brush, value: &str, area: Rect) {
        let style = Style::new(13, 500);
        let scale = brush.painter.scale();
        let Some(label) = brush.text.ellipsized(value, style, area, scale) else {
            return;
        };

        let width = scale.logical_ceil(label.width()).min(area.width);
        let text = area.place(width, area.height, 0.5, 0.5);
        let ink = brush.theme.text1;

        if self.opacity > 0.0 {
            let pill = text.place(width + 10, text.height.min(18), 0.5, 0.5);
            super::caption::paint_pill(brush.painter, brush.theme, pill, self.opacity);
        }

        label.draw(&mut brush.painter.canvas, text, ink, scale);
    }
}

impl From<bool> for ItemSelection {
    fn from(selected: bool) -> Self {
        Self::new(selected, None, 0)
    }
}

fn fade(color: Rgba, opacity: f32) -> Rgba {
    Rgba {
        alpha: (f32::from(color.alpha) * opacity).round() as u8,
        ..color
    }
}

impl Brush<'_, '_> {
    /// Draw a keyboard cursor inside a list or grid viewport without changing selection.
    pub fn item_focus(&mut self, rect: Rect, viewport: Rect) {
        let original = self.painter.clip();
        let clip = original.intersection(viewport);

        if !clip.is_empty() && rect.intersects(clip) {
            self.painter.set_clip(clip);
            self.painter.ring(rect, 8, 1, self.theme.focus);
            self.painter.set_clip(original);
        }
    }
}
