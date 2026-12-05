use crate::{Primaries, Rgb};

/// Row-major 3×3 matrix; each row is dotted with a column vector.
pub(crate) type Matrix = [Rgb; 3];

pub(crate) const ID: Matrix = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

/// CIE 1931 xy chromaticity of the D65 white point.
pub(crate) const D65: [f32; 2] = [0.3127, 0.3290];

/// Bradford cone response matrix, mapping XYZ to sharpened LMS.
pub(crate) const BRADFORD: Matrix = [
    [0.8951, 0.2664, -0.1614],
    [-0.7502, 1.7135, 0.0367],
    [0.0389, -0.0685, 1.0296],
];

/// Smallest determinant accepted before primaries count as singular.
const MIN_DETERMINANT: f32 = 1e-10;

// H.273 limited-range codes at 8 bits: luma spans 16..=235, chroma 16..=240 around 128.
const LIMITED_BLACK_8: f32 = 16.;
const LIMITED_LUMA_SPAN_8: f32 = 219.;
const LIMITED_CHROMA_SPAN_8: f32 = 224.;
const CHROMA_ZERO_8: f32 = 128.;

pub(crate) fn dot(lhs: Rgb, rhs: Rgb) -> f32 {
    lhs[0] * rhs[0] + lhs[1] * rhs[1] + lhs[2] * rhs[2]
}

pub(crate) fn apply(matrix: Matrix, vector: Rgb) -> Rgb {
    matrix.map(|row| dot(row, vector))
}

fn transpose(matrix: Matrix) -> Matrix {
    std::array::from_fn(|column| matrix.map(|row| row[column]))
}

pub(crate) fn mul(lhs: Matrix, rhs: Matrix) -> Matrix {
    let rhs_columns = transpose(rhs);
    lhs.map(|row| rhs_columns.map(|column| dot(row, column)))
}

fn cross(lhs: Rgb, rhs: Rgb) -> Rgb {
    [
        lhs[1] * rhs[2] - lhs[2] * rhs[1],
        lhs[2] * rhs[0] - lhs[0] * rhs[2],
        lhs[0] * rhs[1] - lhs[1] * rhs[0],
    ]
}

/// Inverts through the adjugate: the cofactor rows are cross products of the other two rows.
pub(crate) fn inverse(matrix: Matrix) -> Matrix {
    try_inverse(matrix).expect("singular primaries")
}

pub(crate) fn try_inverse(matrix: Matrix) -> Option<Matrix> {
    let cofactors = [
        cross(matrix[1], matrix[2]),
        cross(matrix[2], matrix[0]),
        cross(matrix[0], matrix[1]),
    ];
    let determinant = dot(matrix[0], cofactors[0]);

    if !determinant.is_finite() || determinant.abs() <= MIN_DETERMINANT {
        return None;
    }

    Some(transpose(cofactors).map(|row| row.map(|value| value / determinant)))
}

/// XYZ of an xy chromaticity at unit luminance.
pub(crate) fn xyz([x, y]: [f32; 2]) -> Rgb {
    [x / y, 1., (1. - x - y) / y]
}

/// Returns the RGB-to-XYZ matrix and the XYZ white of `primaries`.
/// The matrix maps RGB white (1, 1, 1) to that white.
pub(crate) fn basis(primaries: Primaries) -> (Matrix, Rgb) {
    let [red, green, blue, white_point] = match primaries {
        Primaries::Srgb => [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], D65],
        Primaries::DisplayP3 => [[0.68, 0.32], [0.265, 0.690], [0.150, 0.060], D65],
        Primaries::Bt2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046], D65],
        Primaries::Custom(chromaticities) => chromaticities,
    };

    let unscaled = transpose([red, green, blue].map(xyz));
    let white = xyz(white_point);

    // Scale each primary column so the columns sum to the white point.
    let column_scale = apply(inverse(unscaled), white);
    let rgb_to_xyz =
        unscaled.map(|row| std::array::from_fn(|column| row[column] * column_scale[column]));

    (rgb_to_xyz, white)
}

/// Linear RGB conversion between primaries, Bradford-adapting differing whites.
pub(crate) fn conversion(source: Primaries, destination: Primaries) -> Matrix {
    if source == destination {
        return ID;
    }

    let (mut source_to_xyz, source_white) = basis(source);
    let (destination_to_xyz, destination_white) = basis(destination);

    if source_white != destination_white {
        source_to_xyz = mul(adaptation(source_white, destination_white), source_to_xyz);
    }

    mul(inverse(destination_to_xyz), source_to_xyz)
}

/// XYZ matrix that Bradford-adapts colors from one XYZ white to another.
pub(crate) fn adaptation(from_white: Rgb, to_white: Rgb) -> Matrix {
    let from_cones = apply(BRADFORD, from_white);
    let to_cones = apply(BRADFORD, to_white);
    let scaled = std::array::from_fn(|cone| {
        BRADFORD[cone].map(|value| value * to_cones[cone] / from_cones[cone])
    });

    mul(inverse(BRADFORD), scaled)
}

/// Luma coefficient set (Kr, Kb) for Y'CbCr decoding.
#[derive(Clone, Copy)]
pub enum YCbCrCoefficients {
    Bt601,
    Bt709,
    Bt2020,
}

/// Quantization range of Y'CbCr code values.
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

    // H.273 defines limited ranges on 8-bit codes, scaled by 2^(bit_depth - 8).
    let max = ((1u32 << bit_depth) - 1) as f32;
    let step = (1u32 << (bit_depth - 8)) as f32;

    let (y_offset, y_scale, c_scale) = match range {
        YCbCrRange::Full => (0., 1., 1.),
        YCbCrRange::Limited => (
            LIMITED_BLACK_8 * step / max,
            max / (LIMITED_LUMA_SPAN_8 * step),
            max / (LIMITED_CHROMA_SPAN_8 * step),
        ),
    };

    let c_offset = CHROMA_ZERO_8 * step / max;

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
