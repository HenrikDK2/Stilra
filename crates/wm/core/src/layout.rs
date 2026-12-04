#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn clip(self, b: Self) -> Self {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        Self::new(
            x,
            y,
            self.x
                .saturating_add(self.w)
                .min(b.x.saturating_add(b.w))
                .saturating_sub(x)
                .max(0),
            self.y
                .saturating_add(self.h)
                .min(b.y.saturating_add(b.h))
                .saturating_sub(y)
                .max(0),
        )
    }

    pub fn inset(self) -> Self {
        Self::new(
            self.x + 2,
            self.y + 2,
            (self.w - 4).max(0),
            (self.h - 4).max(0),
        )
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Gaps {
    pub inner: Option<i32>,
    pub outer: Option<i32>,
}

fn spacing(length: i32, parts: i32, outer: i32, inner: i32) -> (i32, i32, i32) {
    let spare = length.saturating_sub(parts.saturating_mul(5)).max(0);
    let edge = outer.min(spare / 2);
    let between = if parts > 1 {
        inner.min((spare - edge * 2) / (parts - 1))
    } else {
        0
    };
    (edge, between, length - edge * 2 - between * (parts - 1))
}

pub struct Layout {
    pub(crate) gaps: Gaps,
    pub name: String,
    columns: Vec<Column>,
    explicit_slots: usize,
    overflow: usize,
    keep_empty: bool,
}

struct Column {
    weight: f64,
    slots: Vec<usize>,
}

impl Layout {
    pub(crate) fn new(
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
        for (slot, &col) in order.iter().enumerate() {
            columns[col].slots.push(slot)
        }
        Self {
            gaps: Gaps::default(),
            name,
            columns,
            explicit_slots: order.len(),
            overflow,
            keep_empty,
        }
    }

    /// Writes each occupied slot once. Column membership is indexed when parsing.
    pub fn arrange(&self, w: i32, h: i32, count: usize, mut place: impl FnMut(usize, Rect)) {
        let inner = self.gaps.inner.unwrap_or(0);
        let outer = self.gaps.outer.unwrap_or(0);
        if inner == 0 && outer == 0 {
            self.tiles::<false>(w, h, count, (0, 0), &mut place)
        } else {
            self.tiles::<true>(w, h, count, (inner, outer), &mut place)
        }
    }

    fn tiles<const GAPPED: bool>(
        &self,
        w: i32,
        h: i32,
        count: usize,
        (inner, outer): (i32, i32),
        place: &mut impl FnMut(usize, Rect),
    ) {
        if count == 0 {
            return;
        }
        let extra = count.saturating_sub(self.explicit_slots);
        let occupied = |i: usize, col: &Column| {
            col.slots.first().is_some_and(|&slot| slot < count) || (i == self.overflow && extra > 0)
        };
        let visible = || {
            self.columns
                .iter()
                .enumerate()
                .filter(|(i, c)| self.keep_empty || occupied(*i, c))
        };
        // Scaling before summing also accepts very large finite weights.
        let max_weight = visible().map(|(_, c)| c.weight).fold(0.0, f64::max);
        let total: f64 = visible().map(|(_, c)| c.weight / max_weight).sum();
        let mut remaining = 0;
        let mut max_rows = 1;
        if GAPPED {
            for (i, col) in visible() {
                remaining += 1;
                let slots = col.slots.partition_point(|&slot| slot < count);
                max_rows = max_rows.max(slots + if i == self.overflow { extra } else { 0 });
            }
        }
        let (x, dx, width) = if GAPPED {
            spacing(w, remaining, outer, inner)
        } else {
            (0, 0, w)
        };
        let (y, dy, _) = if GAPPED {
            spacing(h, max_rows as i32, outer, inner)
        } else {
            (0, 0, h)
        };
        let minimum = if GAPPED { 5.min(width / remaining) } else { 0 };
        let mut offset = x;
        let mut prefix = 0.0;
        let mut left = 0;
        for (i, col) in visible() {
            prefix += col.weight / max_weight;
            let mut right = (f64::from(width) * (prefix / total)) as i32;
            if GAPPED {
                remaining -= 1;
                right = right.clamp(left + minimum, width - minimum * remaining);
            }
            let explicit = col.slots.partition_point(|&slot| slot < count);
            let overflow = if i == self.overflow { extra } else { 0 };
            let rows = explicit + overflow;
            let slots = col.slots[..explicit]
                .iter()
                .copied()
                .chain(self.explicit_slots..self.explicit_slots + overflow);
            let height = if GAPPED && rows > 0 {
                h - 2 * y - dy * (rows as i32 - 1)
            } else {
                h
            };
            let mut top = 0;
            for (row, slot) in slots.enumerate() {
                let bottom = (i64::from(height) * (row + 1) as i64 / rows as i64) as i32;
                place(
                    slot,
                    Rect::new(
                        left + offset,
                        top + y + row as i32 * dy,
                        right - left,
                        bottom - top,
                    ),
                );
                top = bottom;
            }
            left = right;
            if GAPPED && remaining > 0 {
                offset += dx;
            }
        }
    }
}
