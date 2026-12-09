//! Panel gamut from EDID chromaticity, validated before it drives color conversion.
use crate::{Primaries, Xy};

/// ITU-R BT.2020 red, green and blue.
const BT2020: [Xy; 3] = [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]];

/// CIE 1976 u'v' of D65.
const D65_UV: [f64; 2] = [0.1978, 0.4683];

/// Largest u'v' distance of the EDID white from D65.
const MAX_WHITE_DELTA: f64 = 0.01;

/// Slack for primaries on the BT.2020 edge, in xy.
const EDGE_TOLERANCE: f64 = 0.005;

/// Smallest triangle area of a usable panel, in xy.
const MIN_AREA: f64 = 0.02;

fn cross([ax, ay]: Xy, [bx, by]: Xy, [cx, cy]: Xy) -> f64 {
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

fn inside(triangle: [Xy; 3], point: Xy, slack: f64) -> bool {
    let signs = [
        cross(triangle[0], triangle[1], point),
        cross(triangle[1], triangle[2], point),
        cross(triangle[2], triangle[0], point),
    ];

    signs.iter().all(|sign| *sign >= -slack) || signs.iter().all(|sign| *sign <= slack)
}

fn uv([x, y]: Xy) -> [f64; 2] {
    let denominator = -2. * x + 12. * y + 3.;

    [4. * x / denominator, 9. * y / denominator]
}

/// The panel's red, green, blue and white xy when they form a sane gamut:
/// finite, a real triangle inside BT.2020, white inside it and near D65.
/// The error says which check failed.
pub fn native_gamut(primaries: &Primaries) -> Result<[[f32; 2]; 4], &'static str> {
    let [red, green, blue, white] = *primaries;

    if primaries
        .iter()
        .flatten()
        .any(|value| !value.is_finite() || *value <= 0. || *value >= 1.)
    {
        return Err("chromaticity out of range");
    }

    if cross(red, green, blue).abs() / 2. < MIN_AREA {
        return Err("primaries do not span a gamut");
    }

    let bt2020 = [BT2020[0], BT2020[1], BT2020[2]];

    if ![red, green, blue]
        .iter()
        .all(|point| inside(bt2020, *point, EDGE_TOLERANCE))
    {
        return Err("primaries outside BT.2020");
    }

    if !inside([red, green, blue], white, 0.) {
        return Err("white outside the primaries");
    }

    let [u, v] = uv(white);

    if (u - D65_UV[0]).hypot(v - D65_UV[1]) > MAX_WHITE_DELTA {
        return Err("white far from D65");
    }

    Ok(primaries.map(|[x, y]| [x as f32, y as f32]))
}
