//! Correlated color temperature to per-channel gains ("night light").

use crate::Primaries;
use crate::Rgb;
use crate::matrix::{apply, basis, inverse, xyz};

/// Temperature at which the display is left neutral.
pub const NEUTRAL_KELVIN: f32 = 6500.;

/// Coldest temperature the Planckian approximation below covers.
pub const MIN_KELVIN: f32 = 1700.;

/// Planckian locus chromaticity, Kim et al. cubic spline fit, 1667 K to 25000 K.
fn blackbody_xy(kelvin: f32) -> [f32; 2] {
    let t = kelvin.clamp(MIN_KELVIN, 25000.);
    let (t2, t3) = (t * t, t * t * t);

    let x = if t < 4000. {
        -0.266_123_9e9 / t3 - 0.234_358_9e6 / t2 + 0.877_695_6e3 / t + 0.179_910
    } else {
        -3.025_846_9e9 / t3 + 2.107_038e6 / t2 + 0.222_634_7e3 / t + 0.240_390
    };

    let y = if t < 2222. {
        -1.106_381_4 * x * x * x - 1.348_110_2 * x * x + 2.185_558_3 * x - 0.202_196_83
    } else if t < 4000. {
        -0.954_947_6 * x * x * x - 1.374_185_9 * x * x + 2.091_37 * x - 0.167_488_67
    } else {
        3.081_758 * x * x * x - 5.873_387 * x * x + 3.751_129_9 * x - 0.370_014_83
    };

    [x, y]
}

/// Linear RGB of the blackbody white at unit luminance.
fn white_rgb(kelvin: f32, primaries: Primaries) -> Rgb {
    let (to_xyz, _) = basis(primaries);

    apply(inverse(to_xyz), xyz(blackbody_xy(kelvin)))
}

/// Linear-light gains in `primaries` that move the neutral white to `kelvin`.
/// The largest gain is 1, so the screen only dims; temperatures at or above
/// `NEUTRAL_KELVIN` return unit gains.
pub(crate) fn gains(kelvin: f32, primaries: Primaries) -> Rgb {
    if !kelvin.is_finite() || kelvin >= NEUTRAL_KELVIN {
        return [1.; 3];
    }

    let target = white_rgb(kelvin, primaries);
    let neutral = white_rgb(NEUTRAL_KELVIN, primaries);
    let relative: Rgb = std::array::from_fn(|channel| (target[channel] / neutral[channel]).max(0.));
    let largest = relative.into_iter().fold(f32::MIN_POSITIVE, f32::max);

    relative.map(|gain| gain / largest)
}
