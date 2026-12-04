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

pub const BUILT_INS: &str =
    "layout master-stack 50 50\nlayout centered 25 50 25 order=2,1,3 overflow=3 empty=keep";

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
    pub fn parse(source: &str) -> Result<Vec<Self>, String> {
        let mut layouts = Vec::new();
        for (index, line) in source.lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let layout = Self::parse_line(line).map_err(|why| format!("{}: {why}", index + 1))?;
            layouts.push(layout);
        }
        if layouts.is_empty() {
            return Err("1: no layout definitions".into());
        }
        Ok(layouts)
    }
    pub(crate) fn parse_line(line: &str) -> Result<Self, String> {
        let mut words = line.split_whitespace();
        if words.next() != Some("layout") {
            return Err("expected 'layout'".into());
        }
        let name = words.next().ok_or("missing layout name")?.to_owned();
        let mut words = words.peekable();
        let mut columns = Vec::new();
        while let Some(text) = words.next_if(|word| !word.contains('=')) {
            let weight = text
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
                .ok_or_else(|| format!("invalid positive column weight '{text}'"))?;
            columns.push(Column {
                weight,
                slots: Vec::new(),
            });
        }
        if columns.is_empty() {
            return Err("expected at least one column weight".into());
        }
        let column = |text: &str| {
            text.parse::<usize>()
                .ok()
                .filter(|&i| i > 0 && i <= columns.len())
                .map(|i| i - 1)
                .ok_or_else(|| format!("invalid column '{text}' (expected 1..={})", columns.len()))
        };
        let mut order = None;
        let mut overflow = None;
        let mut keep_empty = None;
        for option in words {
            let (key, value) = option
                .split_once('=')
                .ok_or_else(|| format!("expected an option, got '{option}'"))?;
            match key {
                "order" if order.is_none() => {
                    order = Some(
                        value
                            .split(',')
                            .map(column)
                            .collect::<Result<Vec<_>, _>>()?,
                    )
                }
                "overflow" if overflow.is_none() => overflow = Some(column(value)?),
                "empty" if keep_empty.is_none() => {
                    keep_empty = Some(match value {
                        "keep" => true,
                        "collapse" => false,
                        _ => return Err("empty must be keep or collapse".into()),
                    })
                }
                "order" | "overflow" | "empty" => return Err(format!("duplicate '{key}' option")),
                _ => return Err(format!("unknown option '{key}'")),
            }
        }
        let order = order.unwrap_or_else(|| (0..columns.len()).collect());
        for (slot, &col) in order.iter().enumerate() {
            columns[col].slots.push(slot)
        }
        Ok(Self {
            name,
            columns,
            explicit_slots: order.len(),
            overflow: overflow.unwrap_or(*order.last().unwrap()),
            keep_empty: keep_empty.unwrap_or(false),
        })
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
