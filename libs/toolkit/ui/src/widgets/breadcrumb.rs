use std::borrow::Cow;

use crate::{Rect, Rgba, text::Style};

use super::Brush;

/// Retains the visible suffix of a hierarchy and resolves pointer hits to items.
///
/// ```
/// use stilra_ui::{Rect, widgets::Breadcrumb};
/// let mut crumbs = Breadcrumb::<String>::default();
/// crumbs.layout(Rect::new(0, 0, 300, 32), ["Recent", "Home"], |label| label.into());
/// assert_eq!(crumbs.hit(2, 2).map(String::as_str), Some("Home"));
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
        ancestors: impl IntoIterator<Item = &'a Q>,
        label: impl for<'b> Fn(&'b Q) -> Cow<'b, str>,
    ) {
        self.items.clear();
        let mut end = area.right() - 22;

        for item in ancestors {
            let width = (label(item).chars().count() as i32 * 8 + 22).clamp(34, 190);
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
        self.items
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map(|(_, item)| item)
    }

    pub fn paint(&self, brush: &mut Brush, label: impl Fn(&T) -> Cow<'_, str>) {
        for (index, (area, item)) in self.items.iter().enumerate() {
            brush.label_left(
                &label(item),
                Style::new(14, if index == 0 { 650 } else { 450 }),
                area.inset(5),
                brush.theme.text1,
            );

            if index != 0 {
                brush.caption(
                    "›",
                    Style::new(14, 400),
                    Rect::new(area.right() - 13, area.y, 13, area.height),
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

impl Breadcrumb<()> {
    /// Paint the entry background while the caller owns text and cursor painting.
    pub fn paint_entry_frame(brush: &mut Brush, area: Rect, radius: i32, border: Option<Rgba>) {
        brush.painter.fill(area, radius, brush.theme.card);

        if let Some(border) = border {
            brush.painter.ring(area, radius, 1, border);
        }
    }
}
