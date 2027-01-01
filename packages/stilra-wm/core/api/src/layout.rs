//! Column layouts: named column weights, slot order and tile rectangles.

pub use stilra_scale::{Rect, Remainder};
mod zones;
pub use zones::Zones;

/// Window border width in logical pixels on each side of a tile.
pub const BORDER: i32 = 2;

/// Smallest tile size in pixels that gaps may not squeeze below.
const MIN_TILE: i32 = 5;

/// Configured gap sizes; `None` means no gap.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Gaps {
    pub inner: Option<i32>,
    pub outer: Option<i32>,
}

/// Resolved gap sizes in pixels.
#[derive(Clone, Copy)]
struct GapSizes {
    inner: i32,
    outer: i32,
}

/// Gap placement along one axis.
#[derive(Default)]
struct Spacing {
    /// Full length before gaps.
    length: i32,
    /// Margin before the first and after the last tile.
    edge: i32,
    /// Gap between neighboring tiles.
    between: i32,
    /// Length left for tiles once all gaps are taken.
    usable: i32,
}

impl Spacing {
    /// No gaps: tiles fill the whole length.
    fn flush(length: i32) -> Self {
        Self {
            length,
            edge: 0,
            between: 0,
            usable: length,
        }
    }
}

/// Fits `parts` tiles into `length`, shrinking gaps so each tile keeps
/// `MIN_TILE` pixels where possible.
fn spacing(length: i32, parts: i32, gaps: GapSizes) -> Spacing {
    let spare = length.saturating_sub(parts.saturating_mul(MIN_TILE)).max(0);
    let edge = gaps.outer.min(spare / 2);

    let between = if parts > 1 {
        gaps.inner.min((spare - edge * 2) / (parts - 1))
    } else {
        0
    };

    Spacing {
        length,
        edge,
        between,
        usable: length - edge * 2 - between * (parts - 1),
    }
}

/// A named column layout.
///
/// Slots are window positions in stacking order. The first `explicit_slots`
/// slots belong to the column chosen in the layout definition; later slots
/// stack in the overflow columns.
#[derive(PartialEq, Debug)]
pub struct Layout {
    pub gaps: Gaps,
    pub name: String,
    columns: Vec<Column>,
    /// Column of each explicit slot.
    slot_columns: Vec<usize>,
    /// Column index receiving slots past `explicit_slots`.
    overflow: usize,
    /// Second overflow column for the built-in centered layout.
    pub alternate: Option<usize>,
    /// Keep width for columns without windows instead of collapsing them.
    keep_empty: bool,
}

#[derive(PartialEq, Debug)]
struct Column {
    /// Relative width against the other visible columns.
    weight: f64,
    /// Explicit slots in this column, ascending.
    slots: Vec<usize>,
}

/// Rows one column shows for a given window count.
#[derive(Clone, Copy)]
struct ColumnRows {
    /// Explicit slots below the window count.
    explicit: usize,
    /// Overflow slots stacked under the explicit ones.
    overflow: usize,
    first_extra: usize,
    stride: usize,
}

impl ColumnRows {
    fn total(self) -> usize {
        self.explicit + self.overflow
    }
}

/// Horizontal extent of one column, relative to the layout origin.
#[derive(Clone, Copy)]
struct ColumnSpan {
    x: i32,
    width: i32,
}

impl Layout {
    pub fn opening_slot(&self, tiled: usize) -> usize {
        if self.alternate.is_some() { tiled } else { 0 }
    }

    /// Column occupied by a slot, including overflow rows.
    pub fn slot_column(&self, slot: usize) -> usize {
        if let Some(&column) = self.slot_columns.get(slot) {
            return column;
        }

        if !(slot - self.slot_columns.len()).is_multiple_of(2) {
            self.alternate.unwrap_or(self.overflow)
        } else {
            self.overflow
        }
    }

    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    /// `weights` holds one entry per column; `order[slot]` is the column of
    /// each explicit slot.
    pub fn new(
        name: String,
        weights: Vec<f64>,
        order: Vec<usize>,
        overflow: usize,
        keep_empty: bool,
    ) -> Self {
        let mut columns: Vec<_> = weights
            .into_iter()
            .map(|weight| Column {
                weight,
                slots: Vec::new(),
            })
            .collect();
        for (slot, &column) in order.iter().enumerate() {
            columns[column].slots.push(slot)
        }

        Self {
            gaps: Gaps::default(),
            name,
            columns,
            slot_columns: order,
            overflow,
            alternate: None,
            keep_empty,
        }
    }

    /// Writes each occupied slot once. Column membership is indexed when parsing.
    /// Configured gaps are multiplied by `gap_scale` (120ths, the output scale).
    pub fn arrange(
        &self,
        w: i32,
        h: i32,
        count: usize,
        gap_scale: u32,
        mut place: impl FnMut(usize, Rect),
    ) {
        let gaps = self.scaled_gaps(gap_scale);

        if gaps.inner == 0 && gaps.outer == 0 {
            self.tiles::<false>(w, h, count, gaps, &mut place)
        } else {
            self.tiles::<true>(w, h, count, gaps, &mut place)
        }
    }

    fn scaled_gaps(&self, gap_scale: u32) -> GapSizes {
        let scaled = |gap: Option<i32>| {
            let gap = i64::from(gap.unwrap_or(0));
            ((gap * i64::from(gap_scale) + 60) / 120).min(i64::from(i32::MAX)) as i32
        };

        GapSizes {
            inner: scaled(self.gaps.inner),
            outer: scaled(self.gaps.outer),
        }
    }

    fn rows(&self, index: usize, column: &Column, count: usize) -> ColumnRows {
        let stride = 1 + usize::from(self.alternate.is_some());
        let first_extra = self.slot_columns.len() + usize::from(self.alternate == Some(index));

        let overflow = if index == self.overflow || self.alternate == Some(index) {
            let extra = count.saturating_sub(first_extra);

            if self.alternate.is_some() {
                extra.div_ceil(2)
            } else {
                extra
            }
        } else {
            0
        };

        ColumnRows {
            explicit: column.slots.partition_point(|&slot| slot < count),
            overflow,
            first_extra,
            stride,
        }
    }

    /// Columns that get width for `count` windows, with their rows.
    fn visible_columns(&self, count: usize) -> impl Iterator<Item = (&Column, ColumnRows)> + Clone {
        self.columns
            .iter()
            .enumerate()
            .map(move |(index, column)| (column, self.rows(index, column, count)))
            .filter(|(_, rows)| self.keep_empty || rows.total() > 0)
    }

    /// `GAPPED` selects the gap math at compile time so the gapless path
    /// stays minimal.
    fn tiles<const GAPPED: bool>(
        &self,
        w: i32,
        h: i32,
        count: usize,
        gaps: GapSizes,
        place: &mut impl FnMut(usize, Rect),
    ) {
        if count == 0 {
            return;
        }

        let vertical = if GAPPED {
            let max_rows = self
                .visible_columns(count)
                .map(|(_, rows)| rows.total())
                .max()
                .unwrap_or(1);
            spacing(h, max_rows as i32, gaps)
        } else {
            Spacing::flush(h)
        };

        self.column_spans::<GAPPED, _>(
            w,
            gaps,
            self.visible_columns(count)
                .map(|(column, rows)| (column.weight, (column, rows))),
            |(column, rows), span| {
                self.place_rows::<GAPPED>(column, rows, span, &vertical, place);
            },
        );
    }

    fn column_spans<const GAPPED: bool, T>(
        &self,
        width: i32,
        gaps: GapSizes,
        columns: impl Iterator<Item = (f64, T)> + Clone,
        mut place: impl FnMut(T, ColumnSpan),
    ) {
        // Scaling before summing also accepts very large finite weights.
        let max_weight = columns
            .clone()
            .map(|(weight, _)| weight)
            .fold(0.0, f64::max);
        let total: f64 = columns.clone().map(|(weight, _)| weight / max_weight).sum();

        let mut remaining = if GAPPED {
            columns.clone().count() as i32
        } else {
            0
        };

        let horizontal = if GAPPED {
            spacing(width, remaining, gaps)
        } else {
            Spacing::flush(width)
        };

        let minimum = if GAPPED {
            MIN_TILE.min(horizontal.usable / remaining)
        } else {
            0
        };

        let mut offset = horizontal.edge;
        let mut prefix = 0.0;
        let mut left = 0;

        for (weight, column) in columns {
            prefix += weight / max_weight;
            let mut right = (f64::from(horizontal.usable) * (prefix / total)) as i32;

            if GAPPED {
                remaining -= 1;
                right = right.clamp(left + minimum, horizontal.usable - minimum * remaining);
            }

            let span = ColumnSpan {
                x: left + offset,
                width: right - left,
            };

            place(column, span);

            left = right;

            if GAPPED && remaining > 0 {
                offset += horizontal.between;
            }
        }
    }

    /// Splits one column's height evenly between its rows.
    fn place_rows<const GAPPED: bool>(
        &self,
        column: &Column,
        rows: ColumnRows,
        span: ColumnSpan,
        vertical: &Spacing,
        place: &mut impl FnMut(usize, Rect),
    ) {
        let row_count = rows.total();
        let slots = column.slots[..rows.explicit]
            .iter()
            .copied()
            .chain((0..rows.overflow).map(|row| rows.first_extra + row * rows.stride));
        let height = if GAPPED && row_count > 0 {
            vertical.length - 2 * vertical.edge - vertical.between * (row_count as i32 - 1)
        } else {
            vertical.length
        };

        let mut top = 0;

        for (row, slot) in slots.enumerate() {
            place(
                slot,
                row_rect(span, vertical, height, row_count, row, &mut top),
            );
        }
    }
}

fn row_rect(
    span: ColumnSpan,
    vertical: &Spacing,
    height: i32,
    rows: usize,
    row: usize,
    top: &mut i32,
) -> Rect {
    let bottom = (i64::from(height) * (row + 1) as i64 / rows as i64) as i32;
    let y = *top + vertical.edge + row as i32 * vertical.between;
    let rect = Rect::new(span.x, y, span.width, bottom - *top);
    *top = bottom;

    rect
}

/// Border strips of `tile` that do not overlap, so blending touches each pixel once.
#[inline]
pub fn strips(tile: Rect, width: i32) -> [Rect; 4] {
    [
        Rect::new(tile.x, tile.y, tile.w, width),
        Rect::new(tile.x, tile.y + tile.h - width, tile.w, width),
        Rect::new(tile.x, tile.y + width, width, tile.h - 2 * width),
        Rect::new(
            tile.x + tile.w - width,
            tile.y + width,
            width,
            tile.h - 2 * width,
        ),
    ]
}
