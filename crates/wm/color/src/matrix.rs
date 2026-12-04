use crate::{Primaries, Rgb};

pub(crate) type Matrix = [Rgb; 3];
pub(crate) const ID: Matrix = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
pub(crate) fn dot(a: Rgb, b: Rgb) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn apply(m: Matrix, v: Rgb) -> Rgb {
    m.map(|r| dot(r, v))
}

fn transpose(m: Matrix) -> Matrix {
    std::array::from_fn(|i| m.map(|row| row[i]))
}

fn mul(a: Matrix, b: Matrix) -> Matrix {
    a.map(|r| transpose(b).map(|c| dot(r, c)))
}

fn cross(a: Rgb, b: Rgb) -> Rgb {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn inverse(m: Matrix) -> Matrix {
    let cof = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    let det = dot(m[0], cof[0]);
    assert!(det.is_finite() && det.abs() > 1e-10, "singular primaries");
    transpose(cof).map(|r| r.map(|x| x / det))
}

fn xyz([x, y]: [f32; 2]) -> Rgb {
    [x / y, 1., (1. - x - y) / y]
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub(crate) fn basis(p: Primaries) -> (Matrix, Rgb) {
    let d65 = [0.3127, 0.3290];
    let [r, g, b, w] = match p {
        Primaries::Srgb => [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], d65],
        Primaries::DisplayP3 => [[0.68, 0.32], [0.265, 0.690], [0.150, 0.060], d65],
        Primaries::Bt2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046], d65],
        Primaries::Custom(v) => v,
    };
    let m = transpose([r, g, b].map(xyz));
    let white = xyz(w);
    let scale = apply(inverse(m), white);
    (
        m.map(|row| std::array::from_fn(|i| row[i] * scale[i])),
        white,
    )
}

pub(crate) fn conversion(s: Primaries, d: Primaries) -> Matrix {
    if s == d {
        return ID;
    }
    let (mut src, sw) = basis(s);
    let (dst, dw) = basis(d);
    if sw != dw {
        let br = [
            [0.8951, 0.2664, -0.1614],
            [-0.7502, 1.7135, 0.0367],
            [0.0389, -0.0685, 1.0296],
        ];
        let a = apply(br, sw);
        let b = apply(br, dw);
        let scaled = std::array::from_fn(|i| br[i].map(|x| x * b[i] / a[i]));
        src = mul(mul(inverse(br), scaled), src);
    }
    mul(inverse(dst), src)
}

#[derive(Clone, Copy)]
pub enum YCbCrCoefficients {
    Bt601,
    Bt709,
    Bt2020,
}

#[derive(Clone, Copy)]
pub enum YCbCrRange {
    Full,
    Limited,
}

/// Returns the H.273 matrix and input offsets for normalized Y, Cb, Cr code values.
/// Subtract the offsets before multiplying. The output is unclamped electrical RGB.
/// Bit depth must be in 8..=16.
pub fn ycbcr_to_rgb(
    coefficients: YCbCrCoefficients,
    range: YCbCrRange,
    bit_depth: u8,
) -> ([[f32; 3]; 3], [f32; 3]) {
    assert!((8..=16).contains(&bit_depth));
    let (kr, kb) = match coefficients {
        YCbCrCoefficients::Bt601 => (0.299, 0.114),
        YCbCrCoefficients::Bt709 => (0.2126, 0.0722),
        YCbCrCoefficients::Bt2020 => (0.2627, 0.0593),
    };
    let kg = 1. - kr - kb;
    let max = ((1u32 << bit_depth) - 1) as f32;
    let step = (1u32 << (bit_depth - 8)) as f32;
    let (y_offset, y_scale, c_scale) = match range {
        YCbCrRange::Full => (0., 1., 1.),
        YCbCrRange::Limited => (16. * step / max, max / (219. * step), max / (224. * step)),
    };
    let c_offset = 128. * step / max;
    let cb = 2. * (1. - kb) * c_scale;
    let cr = 2. * (1. - kr) * c_scale;
    (
        [
            [y_scale, 0., cr],
            [y_scale, -kb * cb / kg, -kr * cr / kg],
            [y_scale, cb, 0.],
        ],
        [y_offset, c_offset, c_offset],
    )
}
