//! Exact area coverage of the region between two linear edges within one strip.

use std::ops::Range;

/// X positions of one edge at the top and bottom of a strip.
#[derive(Clone, Copy)]
pub(super) struct StripEdge {
    pub(super) top_x: f64,
    pub(super) bottom_x: f64,
}

/// Average fraction of a unit-wide column lying left of a linear edge over a strip.
///
/// Offsets are the edge's x at the strip top and bottom, relative to the column's left side.
#[inline]
fn column_fraction_left_of(top_offset: f64, bottom_offset: f64) -> f64 {
    let low = top_offset.min(bottom_offset);
    let high = top_offset.max(bottom_offset);

    if low >= 1. {
        return 1.;
    }

    if high <= 0. {
        return 0.;
    }

    if high == low {
        return low;
    }

    let low_inside = low.clamp(0., 1.);
    let high_inside = high.clamp(0., 1.);
    let area_inside = (high_inside - low_inside) * (high_inside + low_inside) * 0.5;
    let area_right_of_column = (high - low.max(1.)).max(0.);

    (area_inside + area_right_of_column) / (high - low)
}

#[inline]
fn add_full_coverage(columns: &mut [f64], strip_height: f64) {
    for coverage in columns {
        *coverage += strip_height;
    }
}

/// Adds the trapezoid between `left` and `right` over a strip of `strip_height` to `row`.
/// Returns the columns it wrote; the others are unchanged.
#[inline]
pub(super) fn accumulate_span(
    row: &mut [f64],
    left: StripEdge,
    right: StripEdge,
    strip_height: f64,
) -> Range<usize> {
    let left_column = left.top_x as usize;
    let right_column = right.top_x as usize;

    // Fast path: each edge stays inside one column for the whole strip.
    let edges_stay_in_columns = left.top_x.min(left.bottom_x) >= 0.
        && right_column < row.len()
        && left_column == left.bottom_x as usize
        && right_column == right.bottom_x as usize;
    if !edges_stay_in_columns {
        return accumulate_sloped_span(row, left, right, strip_height);
    }

    let left_x = (left.top_x + left.bottom_x) * 0.5;
    let right_x = (right.top_x + right.bottom_x) * 0.5;

    if left_column == right_column {
        row[left_column] += strip_height * (right_x - left_x);
        return left_column..right_column + 1;
    }

    row[left_column] += strip_height * (left_column as f64 + 1. - left_x);
    row[right_column] += strip_height * (right_x - right_column as f64);
    add_full_coverage(&mut row[left_column + 1..right_column], strip_height);

    left_column..right_column + 1
}

/// General case of `accumulate_span`: edges may cross column boundaries within the strip.
#[inline]
fn accumulate_sloped_span(
    row: &mut [f64],
    left: StripEdge,
    right: StripEdge,
    strip_height: f64,
) -> Range<usize> {
    let width = row.len();
    let start = (left.top_x.min(left.bottom_x).floor() as usize).min(width);
    let end = (right.top_x.max(right.bottom_x).ceil() as usize).min(width);

    // Columns fully between both edges for the whole strip.
    let interior_start = (left.top_x.max(left.bottom_x).ceil() as usize).clamp(start, end);
    let interior_end =
        (right.top_x.min(right.bottom_x).floor() as usize).clamp(interior_start, end);
    add_full_coverage(&mut row[interior_start..interior_end], strip_height);

    for column in (start..interior_start).chain(interior_end..end) {
        let column_left = column as f64;
        let left_of_right_edge =
            column_fraction_left_of(right.top_x - column_left, right.bottom_x - column_left);
        let left_of_left_edge =
            column_fraction_left_of(left.top_x - column_left, left.bottom_x - column_left);
        row[column] += strip_height * (left_of_right_edge - left_of_left_edge);
    }

    start..end
}
