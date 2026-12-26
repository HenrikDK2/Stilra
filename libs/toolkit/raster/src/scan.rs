//! Scanline conversion of paths into anti-aliased coverage masks.
//!
//! Each pixel row is cut into horizontal strips at edge vertices and edge crossings.
//! Inside a strip the active edges are ordered and linear, so coverage is integrated
//! exactly per column.

mod coverage;
mod flatten;
mod rasterizer;
#[cfg(test)]
mod tests;

use coverage::StripEdge;
pub(crate) use flatten::{MAX_CURVE_POINTS, Point, contours};
use rasterizer::Rasterizer;

use crate::{FillRule, Path};
use std::ops::Range;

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
    group: u32,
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
            group: 0,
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

/// One axis of a mask that leaves out the middle of the area it was drawn for.
#[derive(Clone, Copy)]
pub(crate) struct Ends {
    /// Kept pixels before the middle.
    pub(crate) before: usize,
    /// Pixels left out.
    pub(crate) middle: usize,
}

impl Ends {
    pub(crate) fn new(area: usize, kept: usize) -> Self {
        let middle = area - kept;
        let before = if middle == 0 { kept } else { kept / 2 };

        Self { before, middle }
    }

    /// Kept pixels before position `at` of the area.
    pub(crate) fn before(self, at: usize) -> usize {
        at.min(self.before).max(at.saturating_sub(self.middle))
    }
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
    groups: Vec<(FillRule, i32)>,
    /// Strips of the current row still to rasterize, split at edge crossings.
    strips: Vec<Strip>,
    /// Coverage of the current pixel row, one value per column.
    row: Vec<f64>,
    /// Curve points and crossing-split work left across all fills and strokes;
    /// `None` limits each call alone.
    pub(crate) allowance: Option<usize>,
}

impl Scan {
    /// Writes the coverage of `path` under `rule` in a `(width, height)` area into `out`,
    /// a mask of size `kept` without the middle columns and rows that do not fit.
    /// Returns the columns of the area that can have coverage.
    pub(crate) fn fill(
        &mut self,
        path: &Path,
        rule: FillRule,
        (width, height): (usize, usize),
        kept: (usize, usize),
        out: &mut [u8],
    ) -> Range<usize> {
        self.fill_paths(std::iter::once((path, rule)), (width, height), kept, out)
    }

    pub(crate) fn fill_paths<P: std::borrow::Borrow<Path>>(
        &mut self,
        paths: impl Iterator<Item = (P, FillRule)>,
        (width, height): (usize, usize),
        kept: (usize, usize),
        out: &mut [u8],
    ) -> Range<usize> {
        out.fill(0);
        self.strips.clear();

        if width == 0 || height == 0 || self.allowance == Some(0) {
            return 0..0;
        }

        self.row.resize(width, 0.);
        let columns = Ends::new(width, kept.0);
        let touched = self.collect_edges(paths, width);
        // The middle of a shape is only left out where it is covered, up to both sides.
        let inked = if kept == (width, height) {
            touched.clone()
        } else {
            0..width
        };

        if self.allowance == Some(0) {
            return 0..0;
        }

        self.active.clear();

        let mut rasterizer = Rasterizer {
            pending: &self.edges,
            active: &mut self.active,
            strips: &mut self.strips,
            row: &mut self.row,
            inked: inked.clone(),
            written: 0..0,
            groups: &mut self.groups,
            height,
            allowance: self.allowance.as_mut(),
            local_budget: MAX_CURVE_POINTS,
            fill_splits: 0,
        };

        let rows = Ends::new(height, kept.1);
        let mut y = 0;

        while y < height {
            let identical_rows_end = rasterizer.rasterize_row(y);

            if rasterizer.is_exhausted() {
                break;
            }

            if kept == (width, height) {
                let start = y * width;
                // `out` starts clear, so only columns with ink need converting.
                let written = rasterizer.written.start.max(inked.start)
                    ..rasterizer.written.end.min(inked.end);

                if !written.is_empty() {
                    let stored = &mut out[start + written.start..start + written.end];
                    store_coverage(&rasterizer.row[written], stored);
                }

                // Vertical boundaries produce identical rows up to the next vertex.
                for repeated in y + 1..identical_rows_end {
                    out.copy_within(start..start + width, repeated * width);
                }
            } else {
                let rows = rows.before(y)..rows.before(identical_rows_end);

                for stored in out.chunks_exact_mut(kept.0).take(rows.end).skip(rows.start) {
                    let (left, right) = stored.split_at_mut(columns.before);
                    store_coverage(rasterizer.row, left);
                    store_coverage(&rasterizer.row[columns.before + columns.middle..], right);
                }
            }

            y = identical_rows_end;
        }

        self.strips.clear();
        touched
    }

    /// Flattens `path` into `edges`, sorted by top. Returns the columns of a mask `width`
    /// wide that it touches.
    fn collect_edges<P: std::borrow::Borrow<Path>>(
        &mut self,
        paths: impl Iterator<Item = (P, FillRule)>,
        width: usize,
    ) -> Range<usize> {
        self.edges.clear();
        self.groups.clear();
        let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut budget = self.allowance.unwrap_or(MAX_CURVE_POINTS);
        let limited = self.allowance.is_some();
        for (path, rule) in paths {
            let group = self.groups.len() as u32;
            self.groups.push((rule, 0));
            contours(
                path.borrow(),
                &mut self.points,
                &mut budget,
                |points, _closed, budget| {
                    let ends = points.iter().cycle().skip(1);
                    let before = self.edges.len();

                    for (&start, &end) in points.iter().zip(ends) {
                        if let Some(mut edge) = Edge::between(start, end) {
                            edge.group = group;
                            self.edges.push(edge);
                        }
                    }

                    // A contour without an edge, such as a lone point, covers nothing.
                    if self.edges.len() > before {
                        for &(x, _) in points.iter() {
                            left = left.min(x);
                            right = right.max(x);
                        }
                    }

                    if limited {
                        *budget = budget.saturating_sub(self.edges.len() - before);
                    }
                    !limited || *budget > 0
                },
            );
            if limited && budget == 0 {
                break;
            }
        }

        if limited {
            self.allowance = Some(budget);
        }

        self.edges
            .sort_unstable_by(|first, second| first.top.total_cmp(&second.top));

        let right = (right.ceil().max(0.) as usize).min(width);
        (left.max(0.) as usize).min(right)..right
    }
}

/// Converts accumulated coverage to mask bytes, rounding to nearest.
#[inline]
fn store_coverage(coverage: &[f64], pixels: &mut [u8]) {
    for (pixel, &value) in pixels.iter_mut().zip(coverage) {
        *pixel = (value.clamp(0., 1.) * 255. + 0.5) as u8;
    }
}
