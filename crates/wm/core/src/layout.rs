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

pub struct Layout {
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
            name,
            columns,
            explicit_slots: order.len(),
            overflow,
            keep_empty,
        }
    }
    /// Writes each occupied slot once. Column membership is indexed when parsing.
    pub fn arrange(&self, w: i32, h: i32, count: usize, mut place: impl FnMut(usize, Rect)) {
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
        let mut prefix = 0.0;
        let mut left = 0;
        for (i, col) in visible() {
            prefix += col.weight / max_weight;
            let right = (f64::from(w) * (prefix / total)) as i32;
            let explicit = col.slots.partition_point(|&slot| slot < count);
            let overflow = if i == self.overflow { extra } else { 0 };
            let rows = explicit + overflow;
            let slots = col.slots[..explicit]
                .iter()
                .copied()
                .chain(self.explicit_slots..self.explicit_slots + overflow);
            let mut top = 0;
            for (row, slot) in slots.enumerate() {
                let bottom = (i64::from(h) * (row + 1) as i64 / rows as i64) as i32;
                place(slot, Rect::new(left, top, right - left, bottom - top));
                top = bottom;
            }
            left = right;
        }
    }
}
