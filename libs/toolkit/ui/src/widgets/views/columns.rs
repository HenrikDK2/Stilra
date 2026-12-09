use crate::{IconKind, Rect, text::Style};

use super::Brush;

const MARKER: i32 = 16;
const DIVIDER_INSET: i32 = 4;
const DIVIDER_RADIUS: i32 = 6;
const DIVIDER_STROKE_INSET: i32 = 8;

/// Details columns with a flexible leading column and fixed content widths.
///
/// ```text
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

/// Fitted column widths shared by the heading, rows, and divider input.
///
/// ```text
/// use stilra_ui::{Rect, widgets::ColumnLayout};
/// let columns = ColumnLayout::fit(320, 24, [140, 80], [72, 48]);
/// let header = Rect::new(0, 0, 320, 32);
/// let drag = columns.grab(header, 144.0, 16).unwrap();
/// assert_eq!(drag.widths(164.0), [160, 80]);
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ColumnLayout<const N: usize> {
    widths: [i32; N],
    minimum: [i32; N],
    gap: i32,
    available: i32,
}

impl<const N: usize> ColumnLayout<N> {
    /// Keep a default layout whose widths have already been fitted.
    pub fn from_fitted(available: i32, gap: i32, widths: [i32; N], minimum: [i32; N]) -> Self {
        Self {
            widths,
            minimum,
            gap,
            available,
        }
    }

    /// Fit preferred widths, reducing spacing before reducing minimum widths.
    pub fn fit(available: i32, gap: i32, preferred: [i32; N], minimum: [i32; N]) -> Self {
        let gaps = N.saturating_sub(1) as i32;
        let minimum_total = minimum.iter().sum::<i32>();
        let gap = gap.min((available - minimum_total).max(0) / gaps.max(1));
        let budget = available - gap * gaps;

        let base = if budget >= minimum_total {
            minimum
        } else {
            [0; N]
        };
        let extra = std::array::from_fn::<_, N, _>(|index| preferred[index] - base[index]);
        let total = extra.iter().sum::<i32>();
        let remaining = (budget - base.iter().sum::<i32>()).min(total);
        let mut assigned = 0;
        let mut consumed = 0;
        let widths = std::array::from_fn(|index| {
            consumed += extra[index];
            let next =
                (i64::from(consumed) * i64::from(remaining) / i64::from(total.max(1))) as i32;
            let width = base[index] + next - assigned;
            assigned = next;
            width
        });

        Self::from_fitted(available, gap, widths, minimum)
    }

    pub fn fields(self, row: Rect) -> [Rect; N] {
        let mut x = row.x;

        self.widths.map(|width| {
            let area = Rect::new(x, row.y, width, row.height);
            x = area.right() + self.gap;
            area
        })
    }

    /// Divider centers, including the final column edge. A divider is `None`
    /// when the columns are squeezed below their minimum widths and cannot be
    /// resized.
    pub fn dividers(self, header: Rect) -> [Option<i32>; N] {
        let reachable = (0..N).all(|index| self.widths[index] >= self.minimum[index]);
        let fields = self.fields(header);

        std::array::from_fn(|index| reachable.then(|| fields[index].right() + DIVIDER_INSET))
    }

    /// Index of the divider nearest to a pointer position, if one is reachable.
    pub fn divider_at(self, header: Rect, x: f64, y: i32) -> Option<usize> {
        let x_pixel = x.floor() as i32;

        if !header.contains(x_pixel, y) {
            return None;
        }

        self.dividers(header)
            .into_iter()
            .enumerate()
            .filter_map(|(index, center)| Some((index, (center? - x_pixel).abs())))
            .filter(|&(_, distance)| distance <= DIVIDER_RADIUS)
            .min_by_key(|&(_, distance)| distance)
            .map(|(index, _)| index)
    }

    /// Resolve the nearest reachable divider, including the final column edge.
    pub fn grab(self, header: Rect, x: f64, y: i32) -> Option<ColumnDrag<N>> {
        let index = self.divider_at(header, x, y)?;
        let free = self.available
            - self.widths.iter().sum::<i32>()
            - self.gap * N.saturating_sub(1) as i32;

        Some(ColumnDrag {
            origin: x,
            index,
            widths: self.widths,
            minimum: self.minimum[index],
            maximum: self.widths[index] + free,
        })
    }

    pub fn widths(self) -> [i32; N] {
        self.widths
    }
}

/// A grabbed divider in logical coordinates, returned by [`ColumnLayout::grab`].
///
/// ```text
/// use stilra_ui::{Rect, widgets::ColumnLayout};
/// let columns = ColumnLayout::fit(220, 24, [100, 60], [72, 48]);
/// let drag = columns.grab(Rect::new(0, 0, 220, 32), 104.0, 16).unwrap();
/// assert_eq!(drag.widths(0.0), [72, 60]);
/// ```
#[derive(Clone, Copy)]
pub struct ColumnDrag<const N: usize> {
    origin: f64,
    index: usize,
    widths: [i32; N],
    minimum: i32,
    maximum: i32,
}

impl<const N: usize> ColumnDrag<N> {
    /// Index of the grabbed divider, matching [`ColumnLayout::dividers`].
    pub fn index(self) -> usize {
        self.index
    }

    pub fn widths(self, x: f64) -> [i32; N] {
        let mut widths = self.widths;
        let original = widths[self.index];
        widths[self.index] = original
            .saturating_add((x - self.origin).round() as i32)
            .clamp(self.minimum, self.maximum);

        widths
    }
}

/// Paints a one-pixel stroke at each resizable divider. `active` is the hovered
/// or dragged divider and gets a stronger stroke.
///
/// ```
/// # use stilra_ui::{Brush, Rect, widgets::{ColumnLayout, column_dividers}};
/// # fn draw(brush: &mut Brush, header: Rect) {
/// let columns = ColumnLayout::fit(320, 24, [140, 80], [72, 48]);
/// column_dividers(brush, header, columns.dividers(header), Some(0));
/// # }
/// ```
pub fn column_dividers(
    brush: &mut Brush,
    header: Rect,
    dividers: impl IntoIterator<Item = Option<i32>>,
    active: Option<usize>,
) {
    if !header.intersects(brush.painter.clip()) {
        return;
    }

    let height = (header.height - 2 * DIVIDER_STROKE_INSET).max(0);

    for (index, center) in dividers.into_iter().enumerate() {
        let Some(x) = center else { continue };

        let color = if active == Some(index) {
            brush.theme.text2
        } else {
            brush.theme.separator
        };

        brush.painter.line(
            Rect::new(x, header.y + DIVIDER_STROKE_INSET, 1, height),
            color,
        );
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
