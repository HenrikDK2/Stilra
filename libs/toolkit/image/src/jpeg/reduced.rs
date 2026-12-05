//! Low-frequency IDCT for JPEG previews.

use super::pixels::sample;

/// Produces a square block of 1, 2 or 4 samples per axis without computing
/// frequencies beyond the reduced image's Nyquist limit.
pub(super) fn idct<const SIDE: usize>(
    coefficients: &[i32; 64],
    quantization: &[u16; 64],
    basis: &[[f64; 8]; 8],
    output: &mut [u8],
) {
    let mut horizontal = [[0.; SIDE]; SIDE];

    for (v, row) in horizontal.iter_mut().enumerate() {
        for (x, weights) in basis[..SIDE].iter().enumerate() {
            row[x] = weights[..SIDE]
                .iter()
                .enumerate()
                .map(|(u, weight)| {
                    let index = v * 8 + u;
                    weight * f64::from(coefficients[index]) * f64::from(quantization[index])
                })
                .sum();
        }
    }

    let (rows, _) = output.as_chunks_mut::<SIDE>();

    for (row, weights) in rows.iter_mut().zip(basis) {
        for (x, pixel) in row.iter_mut().enumerate() {
            let value = weights[..SIDE]
                .iter()
                .enumerate()
                .map(|(v, weight)| weight * horizontal[v][x])
                .sum();
            *pixel = sample(value);
        }
    }
}
