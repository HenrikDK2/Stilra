//! Row and strip scanline rasterization with bounded crossing-split work.

use crate::FillRule;
use std::ops::Range;

use super::{
    Edge, Strip,
    coverage::{StripEdge, accumulate_span},
};

/// Maximum edge-crossing splits performed inside a single pixel row before
/// degrading the rest of the row's strip to midpoint sampling.
pub(super) const MAX_ROW_CROSSING_SPLITS: usize = 64;

/// Maximum edge-crossing splits performed across a single fill before
/// degrading remaining crossing strips to midpoint sampling.
const MAX_FILL_CROSSING_SPLITS: usize = 4096;

/// Active-edge threshold above which non-crossing strips also charge the work budget.
const HIGH_ACTIVE_EDGE_THRESHOLD: usize = 32;

/// Approximate comparison work to sort `active_edges` (`n * bit_width(n)`).
#[inline]
fn strip_sort_cost(active_edges: usize) -> usize {
    let count = active_edges.max(1);
    let log2 = (usize::BITS - count.max(2).leading_zeros()) as usize;
    count.saturating_mul(log2)
}

/// Borrowed `Scan` state while one fill walks down the mask.
pub(super) struct Rasterizer<'a> {
    /// Edges not yet activated, sorted by `top`.
    pub(super) pending: &'a [Edge],
    pub(super) active: &'a mut Vec<Edge>,
    pub(super) strips: &'a mut Vec<Strip>,
    pub(super) row: &'a mut [f64],
    /// Columns of `row` that are read.
    pub(super) inked: Range<usize>,
    /// Columns of `row` that the last rasterized pixel row wrote; the others are zero.
    pub(super) written: Range<usize>,
    pub(super) groups: &'a mut [(FillRule, i32)],
    pub(super) height: usize,
    /// Shared work budget from `Scan::allowance`, or `None` for unbudgeted fills.
    pub(super) allowance: Option<&'a mut usize>,
    /// Per-fill crossing-work budget when no shared `allowance` is set.
    pub(super) local_budget: usize,
    /// Total crossing splits performed in this fill.
    pub(super) fill_splits: usize,
}

impl Rasterizer<'_> {
    #[inline]
    pub(super) fn is_exhausted(&self) -> bool {
        matches!(self.allowance, Some(&mut 0))
    }

    /// Charges `cost` against the shared allowance (if set) or the per-fill local budget.
    /// Returns `true` while budget remains, `false` when it reaches zero.
    #[inline]
    fn charge_work(&mut self, cost: usize) -> bool {
        if let Some(budget) = self.allowance.as_deref_mut() {
            *budget = budget.saturating_sub(cost);
            *budget > 0
        } else {
            self.local_budget = self.local_budget.saturating_sub(cost);
            self.local_budget > 0
        }
    }

    #[inline]
    fn can_split(&self, row_splits: usize) -> bool {
        row_splits < MAX_ROW_CROSSING_SPLITS
            && self.fill_splits < MAX_FILL_CROSSING_SPLITS
            && (self.allowance.is_some() || self.local_budget > 0)
    }

    #[inline]
    fn sort_active_at(&mut self, y: f64) {
        #[cfg(test)]
        super::tests::SORT_COST
            .set(super::tests::SORT_COST.get() + strip_sort_cost(self.active.len()));
        self.active
            .sort_unstable_by(|first, second| first.x_at(y).total_cmp(&second.x_at(y)));
    }

    /// Accumulates coverage of pixel row `y` into `row`.
    ///
    /// Returns the end of the run of rows that are identical to row `y`, at least `y + 1`.
    #[inline]
    pub(super) fn rasterize_row(&mut self, y: usize) -> usize {
        let row_top = y as f64;
        let row_bottom = row_top + 1.;
        let mut identical_rows_end = y + 1;
        let mut strip_top = row_top;
        let mut row_splits = 0;
        let mut sub_strips = 0usize;
        self.row[self.inked.clone()].fill(0.);
        self.written = self.row.len()..0;

        loop {
            self.activate_edges(strip_top);
            let next_vertex = self.next_vertex();

            // With only vertical edges, rows repeat until the next vertex.
            if strip_top == row_top && self.active.iter().all(|edge| edge.slope == 0.) {
                identical_rows_end = identical_rows_end
                    .max(next_vertex as usize)
                    .min(self.height);
            }

            let strip_bottom = row_bottom.min(next_vertex);

            // Charge every non-empty strip when a shared allowance is active so
            // low-edge-count `<use>` fan-outs and multi-vertex rows cannot bypass the budget.
            // Unbudgeted callers (`allowance` is `None`) only charge dense strips locally so
            // normal glyphs and UI shapes never degrade.
            if !self.active.is_empty() {
                let cost = strip_sort_cost(self.active.len());

                if self.allowance.is_some() {
                    let strip_charge = if sub_strips == 0 {
                        (cost >> 3).max(1)
                    } else {
                        cost.max(self.row.len() >> 4)
                    };

                    if !self.charge_work(strip_charge) {
                        return identical_rows_end;
                    }
                } else if self.active.len() > HIGH_ACTIVE_EDGE_THRESHOLD {
                    let strip_charge = if sub_strips == 0 { cost >> 3 } else { cost };
                    self.local_budget = self.local_budget.saturating_sub(strip_charge);
                }
            }

            sub_strips += 1;

            self.rasterize_strip(
                Strip {
                    top: strip_top,
                    bottom: strip_bottom,
                },
                &mut row_splits,
            );

            if self.is_exhausted() || strip_bottom >= row_bottom {
                return identical_rows_end;
            }

            strip_top = strip_bottom;
        }
    }

    /// Drops active edges ending at or above `top` and activates pending edges reaching it.
    #[inline]
    fn activate_edges(&mut self, top: f64) {
        self.active.retain(|edge| edge.bottom > top);

        while let Some((&edge, rest)) = self.pending.split_first() {
            if edge.top > top {
                break;
            }

            if edge.bottom > top {
                self.active.push(edge);
            }

            self.pending = rest;
        }
    }

    /// Nearest height where an active edge ends or a pending edge starts, else the mask height.
    #[inline]
    fn next_vertex(&self) -> f64 {
        let next_start = self
            .pending
            .first()
            .map_or(self.height as f64, |edge| edge.top);
        self.active
            .iter()
            .map(|edge| edge.bottom)
            .fold(next_start, f64::min)
    }

    /// Splits `orig` at edge crossings and accumulates coverage of each crossing-free piece.
    ///
    /// Caps crossing splits per row and per fill, charging the work budget on every split.
    /// Aborts immediately when a shared `Scan::allowance` runs out; degrades the remaining
    /// unaccumulated span `[strip.top, orig.bottom]` to midpoint sampling when a split cap
    /// or the unbudgeted local budget is reached.
    #[inline]
    fn rasterize_strip(&mut self, orig: Strip, row_splits: &mut usize) {
        if self.active.is_empty() {
            return;
        }

        self.strips.clear();
        self.strips.push(orig);

        while let Some(strip) = self.strips.pop() {
            if !self.can_split(*row_splits) {
                self.strips.clear();
                let rest = Strip {
                    top: strip.top,
                    bottom: orig.bottom,
                };
                self.sort_active_at((rest.top + rest.bottom) * 0.5);
                self.accumulate_strip_midpoint(rest);
                return;
            }

            let middle = (strip.top + strip.bottom) * 0.5;
            self.sort_active_at(middle);

            if let Some(crossing) = self.first_crossing(strip) {
                *row_splits += 1;
                self.fill_splits += 1;

                // Each split schedules two child strips, each with its own sort.
                if !self.charge_work(strip_sort_cost(self.active.len()).saturating_mul(2)) {
                    self.strips.clear();

                    if self.is_exhausted() {
                        return;
                    }

                    let rest = Strip {
                        top: strip.top,
                        bottom: orig.bottom,
                    };

                    if strip.bottom != orig.bottom {
                        self.sort_active_at((rest.top + rest.bottom) * 0.5);
                    }

                    self.accumulate_strip_midpoint(rest);
                    return;
                }

                self.strips.push(Strip {
                    top: crossing,
                    bottom: strip.bottom,
                });
                self.strips.push(Strip {
                    top: strip.top,
                    bottom: crossing,
                });
                continue;
            }

            self.accumulate_strip(strip);
        }
    }

    /// Height strictly inside `strip` where two neighbouring active edges swap order.
    #[inline]
    fn first_crossing(&self, strip: Strip) -> Option<f64> {
        self.active.windows(2).find_map(|pair| {
            let left = pair[0];
            let right = pair[1];
            let gap = right.x_at(strip.top) - left.x_at(strip.top);

            if gap >= 0. && right.x_at(strip.bottom) >= left.x_at(strip.bottom) {
                return None;
            }

            let crossing = strip.top + gap / (left.slope - right.slope);
            (strip.top < crossing && crossing < strip.bottom).then_some(crossing)
        })
    }

    /// Adds coverage of every inside span of a crossing-free strip to `row`.
    #[inline]
    fn accumulate_strip(&mut self, strip: Strip) {
        self.accumulate_strip_with(strip, |edge| edge.in_strip(strip));
    }

    /// Adds midpoint-sampled coverage of `strip` to `row` when edges may still cross.
    ///
    /// Relies on `self.active` being sorted by `x_at((strip.top + strip.bottom) * 0.5)` so
    /// every vertical midpoint span satisfies `left <= right`.
    #[inline]
    fn accumulate_strip_midpoint(&mut self, strip: Strip) {
        let middle = (strip.top + strip.bottom) * 0.5;
        self.accumulate_strip_with(strip, |edge| {
            let x = edge.x_at(middle);
            StripEdge {
                top_x: x,
                bottom_x: x,
            }
        });
    }

    #[inline]
    fn accumulate_strip_with(&mut self, strip: Strip, edge_span: impl Fn(Edge) -> StripEdge) {
        let strip_height = strip.bottom - strip.top;
        // A preceding strip may have unbalanced edges. Reset only groups
        // used here when a sparse union has many more groups than edges.
        if self.groups.len() <= self.active.len() {
            for (_, winding) in &mut *self.groups {
                *winding = 0;
            }
        } else {
            for edge in self.active.iter() {
                self.groups[edge.group as usize].1 = 0;
            }
        }

        let mut inside = 0i32;
        let mut span_start = StripEdge {
            top_x: 0.,
            bottom_x: 0.,
        };

        for &edge in self.active.iter() {
            // Union the inside spans before integrating fractional coverage.
            let was_inside = inside > 0;
            let (rule, winding) = &mut self.groups[edge.group as usize];
            inside -= i32::from(rule.is_inside(*winding));
            *winding += edge.winding;
            inside += i32::from(rule.is_inside(*winding));
            let is_inside = inside > 0;

            if !was_inside && is_inside {
                span_start = edge_span(edge);
            }

            if was_inside && !is_inside {
                let columns = accumulate_span(self.row, span_start, edge_span(edge), strip_height);
                self.written.start = self.written.start.min(columns.start);
                self.written.end = self.written.end.max(columns.end);
            }
        }
    }
}

#[test]
fn unbalanced_strip_does_not_change_the_next_rows_coverage() {
    let mut edges = [
        Edge::between((1., 0.), (1., 1.)).unwrap(),
        Edge::between((1., 1.), (1., 2.)).unwrap(),
        Edge::between((3., 2.), (3., 1.)).unwrap(),
    ];
    for edge in &mut edges {
        edge.group = 1;
    }

    // Cover both dense and sparse group resets.
    for count in [2, 3] {
        let mut groups = [
            (FillRule::EvenOdd, 0),
            (FillRule::NonZero, 0),
            (FillRule::EvenOdd, 0),
        ];
        let mut raster = Rasterizer {
            pending: &edges,
            active: &mut Vec::new(),
            strips: &mut Vec::new(),
            row: &mut [0.; 4],
            inked: 0..4,
            written: 0..0,
            groups: &mut groups[..count],
            height: 2,
            allowance: None,
            local_budget: 1024,
            fill_splits: 0,
        };
        raster.rasterize_row(0);
        raster.rasterize_row(1);
        assert_eq!(raster.row, &[0., 1., 1., 0.]);
    }
}
