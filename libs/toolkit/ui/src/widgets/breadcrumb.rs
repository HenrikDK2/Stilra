use std::borrow::Cow;

use crate::{
    IconKind, Rect, Rgba,
    text::{Style, Text},
};

use super::Brush;

const SEPARATOR: i32 = 20;
const PADDING: i32 = 6;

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
/// crumbs.layout(area, text, ["Recent", "Home"], |label| Crumb::Text(label.into()));
/// assert_eq!(crumbs.hit(2, 2).map(String::as_str), Some("Home"));
/// # }
/// ```
pub struct Breadcrumb<T> {
    items: Vec<(Rect, T)>,
}

impl<T> Default for Breadcrumb<T> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<T> Breadcrumb<T> {
    /// Lay out items supplied from the current node toward the root.
    pub fn layout<'a, Q: ToOwned<Owned = T> + ?Sized + 'a>(
        &mut self,
        area: Rect,
        text: &mut Text,
        ancestors: impl IntoIterator<Item = &'a Q>,
        label: impl for<'b> Fn(&'b Q) -> Crumb<'b>,
    ) {
        self.items.clear();
        let mut end = area.right();

        for (index, item) in ancestors.into_iter().enumerate() {
            let content = match label(item) {
                Crumb::Text(value) => text.measure(&value, style(index)).clamp(16, 160) + 2,
                Crumb::Icon(_) => 18,
            };

            let separator = if index == 0 { 0 } else { SEPARATOR };
            let width = content + 2 * PADDING + separator;
            let start = end - width;

            if start < area.x {
                break;
            }

            self.items.push((
                Rect::new(start, area.y, width, area.height),
                item.to_owned(),
            ));
            end = start;
        }

        for (bounds, _) in &mut self.items {
            bounds.x -= end - area.x;
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<&T> {
        self.hit_region(x, y).map(|(_, item)| item)
    }

    pub fn hit_region(&self, x: i32, y: i32) -> Option<(Rect, &T)> {
        self.items
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map(|(area, item)| (*area, item))
    }

    pub fn paint(&self, brush: &mut Brush, label: impl Fn(&T) -> Crumb<'_>) {
        for (index, (area, item)) in self.items.iter().enumerate() {
            let separator = if index == 0 { 0 } else { SEPARATOR };
            let content = Rect::new(
                area.x + PADDING,
                area.y,
                area.width - 2 * PADDING - separator,
                area.height,
            );

            match label(item) {
                Crumb::Text(value) => {
                    brush.label_left(&value, style(index), content, brush.theme.text1);
                }
                Crumb::Icon(kind) => {
                    brush
                        .painter
                        .file_symbol(kind, content, 18, brush.theme.text2);
                }
            }

            if index != 0 {
                brush.painter.glyph(
                    0,
                    IconKind::ChevronRight,
                    Rect::new(area.right() - SEPARATOR, area.y, SEPARATOR, area.height),
                    13,
                    brush.theme.text3,
                );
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

fn style(index: usize) -> Style {
    Style::new(14, if index == 0 { 650 } else { 450 })
}

impl Breadcrumb<()> {
    /// Paint the entry background while the caller owns text and cursor painting.
    pub fn paint_entry_frame(brush: &mut Brush, area: Rect, radius: i32, border: Option<Rgba>) {
        brush.frame(area, radius, brush.theme.card, border);
    }
}
