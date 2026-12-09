//! Scanline conversion of paths into anti-aliased coverage masks.
//!
//! Each pixel row is cut into horizontal strips at edge vertices and edge crossings.
//! Inside a strip the active edges are ordered and linear, so coverage is integrated
//! exactly per column.

mod coverage;
mod flatten;

use coverage::{StripEdge, accumulate_span};
pub(crate) use flatten::{MAX_CURVE_POINTS, Point, contours};

use crate::{FillRule, Path};

/// A non-horizontal polygon edge, oriented from top to bottom.
#[derive(Clone, Copy)]
struct Edge {
    /// X coordinate at `top`.
    x: f64,
    top: f64,
    bottom: f64,
    /// Horizontal change per unit of vertical movement.
    slope: f64,
    /// Winding contribution: +1 for edges drawn downward, -1 for edges drawn upward.
    winding: i32,
}

impl Edge {
    /// Edge from `start` to `end`, or `None` when the segment is horizontal.
    #[inline]
    fn between(start: Point, end: Point) -> Option<Self> {
        if start.1 == end.1 {
            return None;
        }

        let (upper, lower, winding) = if start.1 < end.1 {
            (start, end, 1)
        } else {
            (end, start, -1)
        };

        Some(Self {
            x: upper.0,
            top: upper.1,
            bottom: lower.1,
            slope: (lower.0 - upper.0) / (lower.1 - upper.1),
            winding,
        })
    }

    #[inline]
    fn x_at(self, y: f64) -> f64 {
        self.x + (y - self.top) * self.slope
    }

    #[inline]
    fn in_strip(self, strip: Strip) -> StripEdge {
        StripEdge {
            top_x: self.x_at(strip.top),
            bottom_x: self.x_at(strip.bottom),
        }
    }
}

/// Horizontal band `top..bottom` inside one pixel row.
#[derive(Clone, Copy)]
struct Strip {
    top: f64,
    bottom: f64,
}

/// Scratch buffers for filling paths, reused across fills to avoid allocation.
#[derive(Default)]
pub(crate) struct Scan {
    /// Flattened points of the contour being visited.
    points: Vec<Point>,
    /// All edges of the current path, sorted by `top`.
    edges: Vec<Edge>,
    /// Edges overlapping the current strip.
    active: Vec<Edge>,
    /// Strips of the current row still to rasterize, split at edge crossings.
    strips: Vec<Strip>,
    /// Coverage of the current pixel row, one value per column.
    row: Vec<f64>,
    /// Curve points left across all fills and strokes; `None` limits each call alone.
    pub(crate) allowance: Option<usize>,
}

impl Scan {
    /// Writes the coverage of `path` under `rule` into `out`, a `width * height` mask.
    pub(crate) fn fill(
        &mut self,
        path: &Path,
        rule: FillRule,
        width: usize,
        height: usize,
        out: &mut [u8],
    ) {
        out.fill(0);
        self.row.resize(width, 0.);
        self.collect_edges(path);
        self.active.clear();

        let mut rasterizer = Rasterizer {
            pending: &self.edges,
            active: &mut self.active,
            strips: &mut self.strips,
            row: &mut self.row,
            rule,
            height,
        };

        let mut y = 0;

        while y < height {
            let identical_rows_end = rasterizer.rasterize_row(y);
            store_coverage(rasterizer.row, &mut out[y * width..][..width]);

            // Vertical boundaries produce identical rows up to the next vertex.
            for repeated in y + 1..identical_rows_end {
                out.copy_within(y * width..(y + 1) * width, repeated * width);
            }

            y = identical_rows_end;
        }
    }

    /// Flattens `path` into `edges`, sorted by top.
    fn collect_edges(&mut self, path: &Path) {
        self.edges.clear();
        let mut budget = self.allowance.unwrap_or(MAX_CURVE_POINTS);
        contours(path, &mut self.points, &mut budget, |points, _closed| {
            let ends = points.iter().cycle().skip(1);

            for (&start, &end) in points.iter().zip(ends) {
                if let Some(edge) = Edge::between(start, end) {
                    self.edges.push(edge);
                }
            }
        });

        if self.allowance.is_some() {
            // Every emitted edge is charged, line segments included.
            self.allowance = Some(budget.saturating_sub(self.edges.len()));
        }

        self.edges
            .sort_unstable_by(|first, second| first.top.total_cmp(&second.top));
    }
}

/// Converts accumulated coverage to mask bytes, rounding to nearest.
#[inline]
fn store_coverage(coverage: &[f64], pixels: &mut [u8]) {
    for (pixel, &value) in pixels.iter_mut().zip(coverage) {
        *pixel = (value.clamp(0., 1.) * 255. + 0.5) as u8;
    }
}

/// Borrowed `Scan` state while one fill walks down the mask.
struct Rasterizer<'a> {
    /// Edges not yet activated, sorted by `top`.
    pending: &'a [Edge],
    active: &'a mut Vec<Edge>,
    strips: &'a mut Vec<Strip>,
    row: &'a mut [f64],
    rule: FillRule,
    height: usize,
}

impl Rasterizer<'_> {
    /// Accumulates coverage of pixel row `y` into `row`.
    ///
    /// Returns the end of the run of rows that are identical to row `y`, at least `y + 1`.
    #[inline]
    fn rasterize_row(&mut self, y: usize) -> usize {
        let row_top = y as f64;
        let row_bottom = row_top + 1.;
        let mut identical_rows_end = y + 1;
        let mut strip_top = row_top;
        self.row.fill(0.);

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
            self.rasterize_strip(Strip {
                top: strip_top,
                bottom: strip_bottom,
            });

            if strip_bottom >= row_bottom {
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

    /// Splits `strip` at edge crossings and accumulates coverage of each crossing-free piece.
    #[inline]
    fn rasterize_strip(&mut self, strip: Strip) {
        self.strips.push(strip);

        while let Some(strip) = self.strips.pop() {
            let middle = (strip.top + strip.bottom) * 0.5;
            self.active.sort_unstable_by(|first, second| {
                first.x_at(middle).total_cmp(&second.x_at(middle))
            });

            if let Some(crossing) = self.first_crossing(strip) {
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
        let strip_height = strip.bottom - strip.top;
        let mut winding = 0;
        let mut span_start = StripEdge {
            top_x: 0.,
            bottom_x: 0.,
        };

        for &edge in self.active.iter() {
            let was_inside = self.rule.is_inside(winding);
            winding += edge.winding;
            let is_inside = self.rule.is_inside(winding);

            if !was_inside && is_inside {
                span_start = edge.in_strip(strip);
            }

            if was_inside && !is_inside {
                accumulate_span(self.row, span_start, edge.in_strip(strip), strip_height);
            }
        }
    }
}
