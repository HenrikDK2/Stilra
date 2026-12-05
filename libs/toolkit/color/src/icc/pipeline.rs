//! Bake multidimensional ICC transforms into gamma-spaced display RGB grids.

use super::{
    gamma22_light, invert_response,
    lut::{Clut, Lut},
};

use crate::{
    Rgb,
    matrix::{Matrix, apply, try_inverse},
};

const SIDE: usize = 17;
const MAX_STEPS: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pipeline {
    pub sdr: Clut,
    pub hdr: Clut,
}

impl Pipeline {
    pub fn new(
        forward: Option<&Lut>,
        reverse: Option<&Lut>,
        colorants: [Rgb; 3],
        response: &[Vec<f32>; 3],
    ) -> Self {
        let mut sdr = grid();
        let mut hdr = grid();
        let black = forward.map_or([0.; 3], |lut| lut.to_xyz([0.; 3]));
        let matrix: Matrix =
            std::array::from_fn(|row| colorants.map(|primary| primary[row] - black[row]));
        let xyz = |light: Rgb| {
            let value = apply(matrix, light);
            std::array::from_fn(|axis| value[axis] + black[axis])
        };

        for index in 0..SIDE.pow(3) {
            let light = [index / (SIDE * SIDE), index / SIDE % SIDE, index % SIDE]
                .map(|code| gamma22_light(code as f32 / (SIDE - 1) as f32));
            let target = xyz(light);
            let guess = std::array::from_fn(|axis| invert_response(&response[axis], light[axis]));

            let device = if let Some(reverse) = reverse {
                reverse.to_device(target)
            } else if let Some(forward) = forward {
                invert(forward, target, guess)
            } else {
                guess
            };

            sdr.nodes.extend(device);
            // PQ supplies the panel's absolute transfer. Keep the LUT's channel
            // interaction and remove the SDR per-channel transfer from its codes.
            hdr.nodes.extend(std::array::from_fn::<_, 3, _>(|axis| {
                response_at(&response[axis], device[axis]).powf(1. / 2.2)
            }));
        }

        Self { sdr, hdr }
    }
}

fn grid() -> Clut {
    Clut {
        grid: [SIDE; 3],
        nodes: Vec::with_capacity(SIDE.pow(3) * 3),
    }
}

fn response_at(response: &[f32], signal: f32) -> f32 {
    let position = signal * (response.len() - 1) as f32;
    let low = position as usize;
    let high = (low + 1).min(response.len() - 1);

    response[low] + (response[high] - response[low]) * position.fract()
}

/// Bounded Newton solve for profiles that only supply the forward transform.
/// Keep the nearest visited signal when the target falls outside the measured gamut.
fn invert(lut: &Lut, target: Rgb, mut device: Rgb) -> Rgb {
    let mut value = lut.to_xyz(device);
    let mut error = distance(value, target);

    for _ in 0..MAX_STEPS {
        if error < 1e-10 {
            break;
        }

        let Some(inverse) = try_inverse(jacobian(lut, device)) else {
            break;
        };

        let residual = std::array::from_fn(|axis| target[axis] - value[axis]);
        let step = apply(inverse, residual);
        let mut improved = false;

        for scale in [1., 0.5, 0.25, 0.125] {
            let next =
                std::array::from_fn(|axis| (device[axis] + step[axis] * scale).clamp(0., 1.));
            let measured = lut.to_xyz(next);
            let candidate = distance(measured, target);

            if candidate < error {
                device = next;
                value = measured;
                error = candidate;
                improved = true;
                break;
            }
        }

        if !improved {
            break;
        }
    }

    device
}

fn jacobian(lut: &Lut, device: Rgb) -> Matrix {
    const STEP: f32 = 1. / 256.;
    let columns: Matrix = std::array::from_fn(|axis| {
        let mut low = device;
        let mut high = device;
        low[axis] = (device[axis] - STEP).max(0.);
        high[axis] = (device[axis] + STEP).min(1.);
        let before = lut.to_xyz(low);
        let after = lut.to_xyz(high);

        std::array::from_fn(|channel| (after[channel] - before[channel]) / (high[axis] - low[axis]))
    });

    std::array::from_fn(|row| columns.map(|column| column[row]))
}

fn distance(value: Rgb, target: Rgb) -> f32 {
    value
        .iter()
        .zip(target)
        .map(|(value, target)| (value - target).powi(2))
        .sum()
}
