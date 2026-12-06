use crate::{IconKind, Rect, text::Style};

use super::Brush;

const MARKER: i32 = 16;

/// Details columns with a flexible leading column and fixed content widths.
///
/// ```
/// use stilra_ui::{Rect, widgets::ListColumns};
/// let columns = ListColumns::new([96, 80], 28);
/// let (_, [size, date]) = columns.fields(Rect::new(0, 0, 320, 32), 160);
/// assert_eq!(date.x - size.right(), 28);
/// ```
#[derive(Clone, Copy)]
pub struct ListColumns<const N: usize> {
    trailing: [i32; N],
    gap: i32,
}

impl<const N: usize> ListColumns<N> {
    /// Takes the preferred widths after the flexible first column.
    pub const fn new(trailing: [i32; N], gap: i32) -> Self {
        Self { trailing, gap }
    }

    /// Fits trailing columns into a row. At small widths they contract proportionally.
    pub fn fields(self, row: Rect, first_limit: i32) -> (Rect, [Rect; N]) {
        let count = N as i32;
        let gap = self.gap.min(row.width / (count + 1));
        let available = (row.width - count * gap).max(0);
        let preferred = self.trailing.iter().sum::<i32>().max(1);
        let metadata = preferred.min(available.saturating_sub(available.min(72)));
        let first = Rect::new(
            row.x,
            row.y,
            (available - metadata).min(first_limit),
            row.height,
        );
        let mut x = first.right();
        let mut consumed = 0;
        let trailing = self.trailing.map(|width| {
            let next = consumed + width;
            let fitted = next * metadata / preferred - consumed * metadata / preferred;
            consumed = next;
            let field = Rect::new(x + gap, row.y, fitted, row.height);
            x = field.right();
            field
        });

        (first, trailing)
    }
}

/// A sortable column heading. A right-aligned heading keeps the same text edge
/// when its sort marker appears.
///
/// ```
/// use stilra_ui::widgets::ColumnHeading;
/// let size = ColumnHeading::new("Size").right_aligned().sorted(Some(false));
/// ```
pub struct ColumnHeading<'a> {
    title: &'a str,
    right: bool,
    descending: Option<bool>,
}

impl<'a> ColumnHeading<'a> {
    pub const STYLE: Style = Style::new(12, 550);

    /// A left-aligned heading without a sort marker.
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            right: false,
            descending: None,
        }
    }

    pub fn right_aligned(mut self) -> Self {
        self.right = true;
        self
    }

    pub fn sorted(mut self, descending: Option<bool>) -> Self {
        self.descending = descending;
        self
    }

    /// Minimum width for a heading including its sort marker.
    pub fn min_width(&self, text_width: i32) -> i32 {
        text_width + MARKER
    }

    fn paint(self, brush: &mut Brush, area: Rect) {
        let label_width = brush.text.measure(self.title, Self::STYLE);
        let marker = self
            .descending
            .filter(|_| area.width >= self.min_width(label_width));
        let reserve = marker.map_or(0, |_| MARKER);

        if self.right {
            let label = Rect::from_edges(area.x + reserve, area.y, area.right(), area.bottom());
            brush.label_right(self.title, Self::STYLE, label, brush.theme.text3);
        } else {
            let label = Rect::new(area.x, area.y, area.width - reserve, area.height);
            brush.label_left(self.title, Self::STYLE, label, brush.theme.text3);
        }

        if let Some(descending) = marker {
            let x = if self.right {
                area.right() - label_width - MARKER
            } else {
                area.right() - MARKER
            };

            let icon = if descending {
                IconKind::ChevronDown
            } else {
                IconKind::ChevronUp
            };
            let marker = Rect::new(x, area.y, MARKER, area.height);
            brush.painter.glyph(0, icon, marker, 14, brush.theme.text2);
        }
    }
}

/// Paints a list heading row with a shared separator.
///
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::{ColumnHeading, column_headers}};
/// # fn draw(brush: &mut Brush, area: Rect) {
/// column_headers(brush, area, [(area, ColumnHeading::new("Name"))]);
/// # }
/// ```
pub fn column_headers<'a>(
    brush: &mut Brush,
    area: Rect,
    columns: impl IntoIterator<Item = (Rect, ColumnHeading<'a>)>,
) {
    if !area.intersects(brush.painter.clip()) {
        return;
    }

    brush.painter.line(
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
        brush.theme.separator,
    );

    for (column, heading) in columns {
        heading.paint(brush, column);
    }
}
