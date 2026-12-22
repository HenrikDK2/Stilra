//! The SDR-to-BT.2020 matrix the compositor builds, from chromaticities.

use super::{PRIMARIES, Primaries};
use std::sync::LazyLock;

pub(super) type Matrix = [[f64; 3]; 3];

const BT2020: Primaries = [
    [0.708, 0.292],
    [0.170, 0.797],
    [0.131, 0.046],
    [0.3127, 0.3290],
];
const SRGB: Primaries = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], [0.3127, 0.3290]];

fn mul(left: &Matrix, right: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|col| (0..3).map(|k| left[row][k] * right[k][col]).sum())
    })
}

pub(super) fn apply(matrix: &Matrix, vector: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|row| (0..3).map(|k| matrix[row][k] * vector[k]).sum())
}

fn cross(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| {
        let (next, last) = ((k + 1) % 3, (k + 2) % 3);
        first[next] * second[last] - first[last] * second[next]
    })
}

/// Inverse by the adjugate: column `k` is the cross product of the other two rows.
pub(super) fn invert(matrix: &Matrix) -> Matrix {
    let [top, middle, bottom] = *matrix;
    let columns = [
        cross(middle, bottom),
        cross(bottom, top),
        cross(top, middle),
    ];
    let det: f64 = (0..3).map(|k| top[k] * columns[0][k]).sum();

    std::array::from_fn(|row| std::array::from_fn(|col| columns[col][row] / det))
}

/// Linear RGB of `primaries` to XYZ.
fn basis(primaries: &Primaries) -> Matrix {
    let xyz = primaries.map(|[x, y]| [x / y, 1.0, (1.0 - x - y) / y]);
    let columns: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| xyz[c][r]));
    let scale = apply(&invert(&columns), xyz[3]);

    std::array::from_fn(|r| std::array::from_fn(|c| columns[r][c] * scale[c]))
}

/// Linear SDR RGB to linear BT.2020, the way the compositor builds it: `native` maps
/// sRGB codes onto the panel gamut (negative lobes clipped, near-unit rows normalised).
/// Comparing a frame needs it for every colour, so each is built once.
pub(super) fn matrix(native: bool) -> &'static Matrix {
    static MATRICES: [LazyLock<Matrix>; 2] = [
        LazyLock::new(|| build(false)),
        LazyLock::new(|| build(true)),
    ];

    &MATRICES[usize::from(native)]
}

fn build(native: bool) -> Matrix {
    let panel = PRIMARIES.map(|point| point.map(|v| (v * 1024.0).round() / 1024.0));
    let source = basis(if native { &panel } else { &SRGB });
    let m = mul(&invert(&basis(&BT2020)), &source);

    if !native {
        return m;
    }

    m.map(|row| {
        let row = row.map(|v| v.max(0.0));
        let sum: f64 = row.iter().sum();

        if (sum - 1.0).abs() < 0.02 {
            row.map(|v| v / sum)
        } else {
            row
        }
    })
}
