use crate::{Rect, text::Style};

use super::Brush;

/// A stack of collapsible sections whose rows are borrowed from the caller.
///
/// ```
/// use stilra_ui::{Rect, widgets::SectionList};
/// let mut sections = SectionList::<1>::default();
/// sections.toggle(0);
/// let rows = sections.section(0, "Places", ["Home", "Recent"]);
/// assert_eq!(sections.layout(Rect::new(0, 0, 200, 200), rows, |_| 32).count(), 1);
/// ```
pub struct SectionList<const N: usize> {
    collapsed: [bool; N],
}

impl<const N: usize> Default for SectionList<N> {
    fn default() -> Self {
        Self {
            collapsed: [false; N],
        }
    }
}

impl<const N: usize> SectionList<N> {
    pub fn toggle(&mut self, index: usize) {
        self.collapsed[index] = !self.collapsed[index];
    }

    pub fn section<T>(
        &self,
        index: usize,
        heading: T,
        rows: impl IntoIterator<Item = T>,
    ) -> impl Iterator<Item = T> {
        let collapsed = self.collapsed[index];
        std::iter::once(heading).chain(rows.into_iter().take(if collapsed {
            0
        } else {
            usize::MAX
        }))
    }

    pub fn layout<T>(
        &self,
        area: Rect,
        rows: impl IntoIterator<Item = T>,
        height: impl Fn(&T) -> i32,
    ) -> impl Iterator<Item = (Rect, T)> {
        rows.into_iter()
            .scan(area.y + 8, move |top, row| {
                let bounds = Rect::new(area.x + 10, *top, area.width - 20, height(&row));
                *top += bounds.height;
                (bounds.bottom() <= area.bottom()).then_some((bounds, row))
            })
            .fuse()
    }

    pub fn paint_heading(brush: &mut Brush, area: Rect, label: &str) {
        brush.label_left(label, Style::new(11, 550), area.inset(7), brush.theme.text3);
    }

    pub fn paint_link(
        brush: &mut Brush,
        area: Rect,
        [icon, label]: [&str; 2],
        active: bool,
        enabled: bool,
    ) {
        Self::paint_link_with(brush, area, label, active, enabled, |brush, area, color| {
            brush.caption(icon, Style::new(18, 450), area, color);
        });
    }

    /// Paint a link whose icon is available without a symbol font.
    pub fn paint_icon_link(
        brush: &mut Brush,
        area: Rect,
        icon: crate::IconKind,
        label: &str,
        active: bool,
        enabled: bool,
    ) {
        Self::paint_link_with(brush, area, label, active, enabled, |brush, area, color| {
            brush.painter.file_symbol(icon, area, 18, color);
        });
    }

    fn paint_link_with(
        brush: &mut Brush,
        area: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        icon: impl FnOnce(&mut Brush, Rect, crate::Rgba),
    ) {
        if active {
            brush.painter.fill(area.inset(1), 8, brush.theme.soft);
        }

        let icon_area = Rect::new(area.x + 6, area.y, 23, area.height);
        let label_area = Rect::from_edges(area.x + 34, area.y, area.right() - 6, area.bottom());

        let ink = if enabled {
            brush.theme.text1
        } else {
            brush.theme.text3
        };

        let glyph = if active {
            brush.theme.accent_text
        } else {
            brush.theme.text2
        };
        icon(brush, icon_area, glyph);
        brush.label_left(label, Style::new(13, 450), label_area, ink);
    }
}
