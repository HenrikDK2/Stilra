//! Bilinear blending of one stripe in `f32` lanes. Channels too close to a rounding tie are
//! reported, so the caller recomputes those pixels in `f64`.

use super::{AxisSample, COLUMNS, Source};

/// Four channels per column, interleaved like the pixels.
type Lanes = [[f32; 4]; COLUMNS];

/// Adding this rounds a small `f32` to the nearest integer, left in its low mantissa bits.
const ROUND: f32 = 12_582_912.;
/// Rounds exact ties up, as the `f64` path does; smaller than any step between exact sums.
const TIE_UP: f32 = 1. / 32768.;
/// The two blends add less than 20 rounding errors of at most `255 * 2^-24` each, and
/// `TIE_UP` shifts the sum.
const TOLERANCE: f32 = 20. * 255. * (f32::EPSILON / 2.) + TIE_UP;

/// Channels are 8 bits: with weights of 7 bits every product and sum fits an `f32` exactly.
fn exact(weight: f64) -> bool {
    (weight * 128.).fract() == 0.
}

/// The columns of a stripe and the last two source rows blended across them.
pub(super) struct Stripe {
    weights: Lanes,
    exact: bool,
    rows: [Lanes; 2],
    held: [Option<usize>; 2],
}

impl Stripe {
    pub(super) fn new() -> Self {
        Self {
            weights: [[0.; 4]; COLUMNS],
            exact: true,
            rows: [[[0.; 4]; COLUMNS]; 2],
            held: [None; 2],
        }
    }

    pub(super) fn start(&mut self, columns: &[AxisSample]) {
        for (weight, column) in self.weights.iter_mut().zip(columns) {
            *weight = [column.far_weight as f32; 4];
        }
        self.exact = columns.iter().all(|column| exact(column.far_weight));
        self.held = [None; 2];
    }

    /// Blends source row `index` across the columns, unless it still is.
    fn load(
        &mut self,
        index: usize,
        columns: &[AxisSample],
        source: &Source<'_, impl Fn(u32) -> u32>,
    ) -> usize {
        let slot = index % 2;

        if self.held[slot] == Some(index) {
            return slot;
        }

        let row = source.row(index);
        let mut near = [[0; 4]; COLUMNS];
        let mut far = [[0; 4]; COLUMNS];
        for ((near, far), column) in near.iter_mut().zip(&mut far).zip(columns) {
            *near = (source.premultiply)(row[column.near]).to_le_bytes();
            *far = (source.premultiply)(row[column.far]).to_le_bytes();
        }

        // Icons are far narrower than a stripe.
        let used = 4 * columns.len();
        let sources = near.as_flattened()[..used].iter().zip(far.as_flattened());
        let blended = self.rows[slot].as_flattened_mut().iter_mut();
        for ((blended, (&near, &far)), weight) in
            blended.zip(sources).zip(self.weights.as_flattened())
        {
            let near = f32::from(near);
            *blended = near + (f32::from(far) - near) * weight;
        }

        self.held[slot] = Some(index);
        slot
    }

    /// Blends rows `near` and `far` of the source into `pixels`. Calls `unsure` for every
    /// column whose rounding needs more than an `f32`; the other pixels are final.
    pub(super) fn blend(
        &mut self,
        columns: &[AxisSample],
        row: AxisSample,
        source: &Source<'_, impl Fn(u32) -> u32>,
        mut unsure: impl FnMut(usize) -> u32,
        pixels: &mut [u32; COLUMNS],
    ) {
        let top = self.load(row.near, columns, source);
        let bottom = self.load(row.far, columns, source);
        let weight = row.far_weight as f32;
        let mut bytes = [[0_u8; 4]; COLUMNS];
        let mut error = [[0_f32; 4]; COLUMNS];
        let rows = self.rows[top]
            .as_flattened()
            .iter()
            .zip(self.rows[bottom].as_flattened());
        let used = 4 * columns.len();
        let output = bytes.as_flattened_mut()[..used]
            .iter_mut()
            .zip(error.as_flattened_mut());

        for ((byte, error), (top, bottom)) in output.zip(rows) {
            let value = top + (bottom - top) * weight + TIE_UP;
            let rounded = value + ROUND;
            *byte = rounded.to_bits() as u8;
            *error = (value - (rounded - ROUND)).abs();
        }

        for (pixel, bytes) in pixels.iter_mut().zip(bytes).take(columns.len()) {
            *pixel = u32::from_le_bytes(bytes);
        }
        if self.exact && exact(row.far_weight) {
            return;
        }

        let near_tie = |error: &f32| *error >= 0.5 - TOLERANCE;
        let any = error.as_flattened()[..used]
            .iter()
            .fold(0, |any, error| any | u32::from(near_tie(error)));
        if any != 0 {
            for (column, error) in error.iter().enumerate().take(columns.len()) {
                if error.iter().any(near_tie) {
                    pixels[column] = unsure(column);
                }
            }
        }
    }
}
