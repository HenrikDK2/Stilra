use std::borrow::Cow;

use crate::{
    IconKind, Rect, Rgba, Scale,
    text::{Style, Text},
};

use super::Brush;

mod layout;

use layout::{Content, fit_items};

const STYLE: Style = Style::new(14, 450);
const FADE_NS: u64 = 100_000_000;

struct Item<T> {
    value: Option<T>,
    content: Content,
    fill: Rect,
    hit: Rect,
}

/// Content of an individual breadcrumb.
///
/// ```
/// use stilra_ui::{IconKind, widgets::Crumb};
/// let root = Crumb::Icon(IconKind::Drive);
/// let child = Crumb::Text("Downloads".into());
/// ```
pub enum Crumb<'a> {
    Text(Cow<'a, str>),
    Icon(IconKind),
}

/// Retains the visible suffix of a hierarchy and resolves pointer hits to items.
///
/// ```
/// use stilra_ui::{Rect, text::Text, widgets::{Breadcrumb, Crumb}};
/// # fn example(text: &mut Text) {
/// let mut crumbs = Breadcrumb::<String>::default();
/// let area = Rect::new(0, 0, 300, 32);
/// crumbs.layout(area, 1.into(), text, ["Recent", "Home"], |label| Crumb::Text(label.into()));
/// assert_eq!(crumbs.hit(8, 16).map(String::as_str), Some("Home"));
/// # }
/// ```
pub struct Breadcrumb<T> {
    items: Vec<Item<T>>,
    hover: Option<usize>,
    fade: Option<u64>,
    pressed: Option<usize>,
    mask_y: i32,
}

impl<T> Default for Breadcrumb<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            hover: None,
            fade: None,
            pressed: None,
            mask_y: 0,
        }
    }
}

impl<T> Breadcrumb<T> {
    /// Lay out items supplied from the current node toward the root.
    pub fn layout<'a, Q: ToOwned<Owned = T> + ?Sized + 'a>(
        &mut self,
        area: Rect,
        scale: Scale,
        text: &mut Text,
        ancestors: impl IntoIterator<Item = &'a Q>,
        label: impl for<'b> Fn(&'b Q) -> Crumb<'b>,
    ) {
        self.clear_pointer();
        self.items.clear();
        let bounds = area.scaled(scale);
        let padding = scale.physical(8);
        let gap = even(scale.physical(20));
        let height = (scale.physical(24).min(bounds.height) / 2) * 2;
        let middle = bounds.y + bounds.height / 2;
        let ink_mid = |text: &mut Text, value| {
            text.label(value, STYLE, area.height, scale)
                .map_or(0, |label| {
                    let ink = label.ink_bounds();
                    2 * ink.y + ink.height
                })
        };

        self.mask_y = middle - (ink_mid(text, "H") + ink_mid(text, "x") + 2) / 4;

        let ellipsis = text
            .transient_label("…", STYLE, area.height, scale)
            .map(Content::text);
        let make = |text: &mut Text, value| match label(value) {
            Crumb::Text(value) => text
                .transient_label(&value, STYLE, area.height, scale)
                .map(Content::text),
            Crumb::Icon(kind) => Some(Content::Icon(kind, even(scale.physical(16)).min(height))),
        };

        let values = ancestors
            .into_iter()
            .filter_map(|value| make(text, value).map(|body| (Some(value), body)))
            .collect();
        let space = |body: &Content| body.width() + 2 * padding + gap;
        let fit = |value, limit| {
            let Crumb::Text(value) = label(value) else {
                return None;
            };

            let width = limit - 2 * padding - gap;

            if width <= 0 {
                return None;
            }

            text.transient_fitted_label(&value, STYLE, area.height, width, scale)
                .map(Content::text)
                .filter(|body| space(body) <= limit)
        };

        let minimum = even(scale.physical(32)) + 2 * padding + gap;
        let visible = fit_items(values, ellipsis, (bounds.width + gap, minimum), space, fit);
        let mut x = bounds.x;

        for (value, content) in visible.into_iter().rev() {
            let fill = Rect::new(
                x,
                middle - height / 2,
                content.width() + 2 * padding,
                height,
            );
            let left = -scale.logical_ceil(-x);
            let right = scale.logical_ceil(fill.right());
            let hit = Rect::new(left, area.y, right - left, area.height);
            self.items.push(Item {
                value: value.map(ToOwned::to_owned),
                content,
                fill,
                hit,
            });
            x = fill.right() + gap;
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<&T> {
        self.hit_region(x, y).map(|(_, item)| item)
    }

    pub fn hit_region(&self, x: i32, y: i32) -> Option<(Rect, &T)> {
        let item = &self.items[self.index_at(x, y)?];
        Some((item.hit, item.value.as_ref()?))
    }

    fn index_at(&self, x: i32, y: i32) -> Option<usize> {
        self.items
            .iter()
            .position(|item| item.value.is_some() && item.hit.contains(x, y))
    }

    pub fn hover(
        &mut self,
        at: Option<(i32, i32)>,
        fade_from: impl FnOnce() -> Option<u64>,
    ) -> [Option<Rect>; 2] {
        let next = at.and_then(|(x, y)| self.index_at(x, y));

        if next == self.hover {
            return [None; 2];
        }

        let previous = std::mem::replace(&mut self.hover, next);
        self.fade = next.and_then(|_| fade_from());

        [previous, next].map(|index| index.map(|index| self.items[index].hit))
    }

    pub fn press(&mut self, x: i32, y: i32) -> Option<Rect> {
        let index = self.index_at(x, y)?;
        self.pressed = Some(index);

        Some(self.items[index].hit)
    }

    pub fn release(&mut self, x: i32, y: i32) -> Option<(Rect, Option<&T>)> {
        let index = self.pressed.take()?;
        let item = &self.items[index];
        let clicked = (self.index_at(x, y) == Some(index))
            .then_some(item.value.as_ref())
            .flatten();

        Some((item.hit, clicked))
    }

    pub fn clear_pointer(&mut self) {
        self.hover = None;
        self.pressed = None;
        self.fade = None;
    }

    pub fn advance(&mut self, now: impl FnOnce() -> u64) -> Option<Rect> {
        let start = self.fade?;

        if now().saturating_sub(start) >= FADE_NS {
            self.fade = None;
        }

        self.hover.map(|index| self.items[index].hit)
    }

    pub fn paint(&self, brush: &mut Brush, now: u64, drop: Option<Rect>) {
        let scale = brush.painter.scale();
        let radius = scale.physical(5);
        let chevron = even(scale.physical(12));
        let mut previous: Option<Rect> = None;

        for (index, item) in self.items.iter().enumerate() {
            let fill = item.fill;
            let middle = fill.y + fill.height / 2;

            if let Some(left) = previous {
                let center = (left.right() + fill.x) / 2;
                let area = Rect::new(center - chevron / 2, middle - chevron / 2, chevron, chevron);
                let muted = Rgba {
                    alpha: 128,
                    ..brush.theme.text1
                };

                brush
                    .painter
                    .glyph_pixels(0, IconKind::ChevronRight, area, muted);
            }

            previous = Some(fill);
            let accepting = drop == Some(item.hit);
            let hovered = self.hover == Some(index);

            let alpha = if accepting {
                18
            } else if hovered && self.pressed == Some(index) {
                29
            } else if hovered {
                self.fade.map_or(18, |start| {
                    let elapsed = now.saturating_sub(start).min(FADE_NS);
                    (18 * elapsed / FADE_NS) as u8
                })
            } else {
                0
            };
            brush
                .painter
                .fill_pixels(fill, radius, Rgba::new(255, 255, 255, alpha));

            if accepting {
                let accent = Rgba {
                    alpha: 128,
                    ..brush.theme.accent
                };

                brush.painter.ring_pixels(fill, radius, 1, accent);
            }

            let color = if hovered || accepting || index + 1 == self.items.len() {
                brush.theme.text1
            } else {
                Rgba {
                    alpha: 179,
                    ..brush.theme.text1
                }
            };

            match &item.content {
                Content::Text(label, ink) => {
                    let x = fill.x + (fill.width - ink.width) / 2 - ink.x;
                    label.draw_pixels(&mut brush.painter.canvas, x, self.mask_y, color);
                }
                Content::Icon(kind, size) => {
                    let square = fill.place(*size, *size, 0.5, 0.5);
                    brush.painter.glyph_pixels(0, *kind, square, color);
                }
            }
        }
    }

    pub fn paint_entry(
        brush: &mut Brush,
        area: Rect,
        value: &str,
        placeholder: Option<&str>,
        invalid: bool,
    ) {
        let border = invalid.then_some(brush.theme.danger);
        Breadcrumb::paint_entry_frame(brush, area, 9, border);

        let hint = placeholder.filter(|_| value.is_empty());
        brush.label_left(
            hint.unwrap_or(value),
            Style::new(14, 450),
            area.inset(6),
            if hint.is_some() {
                brush.theme.text3
            } else {
                brush.theme.text1
            },
        );
    }
}

fn even(size: i32) -> i32 {
    (size + 1) / 2 * 2
}

impl Breadcrumb<()> {
    /// Paint the entry background while the caller owns text and cursor painting.
    pub fn paint_entry_frame(brush: &mut Brush, area: Rect, radius: i32, border: Option<Rgba>) {
        brush.frame(area, radius, brush.theme.card, border);
    }
}
