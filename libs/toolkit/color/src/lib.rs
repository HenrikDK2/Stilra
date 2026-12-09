//! Display-referred RGB in absolute cd/m². SDR diffuse white follows ITU-R BT.2408.
//! PQ follows SMPTE ST 2084. HLG uses the ITU-R BT.2100 OETF and luminance-dependent
//! display OOTF. Highlight roll-off uses the Hermite EETF in ITU-R BT.2390-7 §5.4.1.
//! RGB bases are normalized to their xy white and adapted with Bradford cone scaling.
#![forbid(unsafe_code)]
mod curve;
mod description;
mod icc;
mod icc_output;
mod matrix;
mod rgba;
mod rows;
mod shader;
mod spans;
mod temperature;
mod tone;
mod yuv;

pub use curve::{pq_decode, pq_encode};
pub use description::{
    ColorDescription, Luminance, MasteringDisplay, Options, Primaries, Transfer,
};

pub use icc::IccProfile;
pub use icc_output::{IccGrid, IccPq, IccSdr};
pub use rgba::Rgba;
pub use shader::ShaderTransform;

pub use temperature::{MIN_KELVIN, NEUTRAL_KELVIN};

pub use matrix::{YCbCrCoefficients, YCbCrRange, ycbcr_to_rgb};

pub use yuv::{ChromaOffset, ChromaSiting, YuvDecoder, YuvFormat, YuvImage};

pub use rows::{
    HdrKernel, HdrLookupTables, HdrOverKernel, HdrTables, Input, Rows, SdrKernel, SdrPqRows,
    dither8,
};

use curve::{Curve, PQ_PEAK};
use matrix::{ID, Matrix, apply, conversion, dot, mul};
use tone::Eetf;

/// Red, green and blue components; signal or light depending on context.
pub type Rgb = [f32; 3];

/// Converts straight full-range RGB signals between two color descriptions.
#[derive(Clone)]
pub struct Transform {
    src: Curve,
    dst: Curve,
    /// Linear source RGB to linear destination RGB, after any vividness stretch.
    matrix: Matrix,
    /// Present when the source peak exceeds the destination peak.
    tone: Option<Eetf>,
    /// Output equals input; set only when no step changes a signal.
    identity: bool,
}

impl Transform {
    /// Convert surface content with relative RGB white anchored to output white.
    ///
    /// ```text
    /// use stilra_color::{ColorDescription, Options, Transform};
    /// let output = ColorDescription::default();
    /// let source = output.with_reference_white(80.);
    /// assert!(Transform::from_surface(&source, &output, Options::default()).is_identity());
    /// ```
    pub fn from_surface(src: &ColorDescription, dst: &ColorDescription, options: Options) -> Self {
        Self::new(
            &src.with_reference_white(dst.luminance.reference_white),
            dst,
            options,
        )
    }

    /// Requires finite physical luminances and nonsingular RGB primaries.
    pub fn new(src: &ColorDescription, dst: &ColorDescription, options: Options) -> Self {
        let mut matrix = conversion(src.primaries, dst.primaries);
        stretch_toward_identity(&mut matrix, vividness_stretch(src, options));

        if let Some(display) = options.display {
            matrix = mul(conversion(dst.primaries, display), matrix);
            normalize_rows(&mut matrix);
        }

        let gains = options
            .temperature
            .map_or([1.; 3], |kelvin| temperature::gains(kelvin, dst.primaries));

        // One gain per destination channel scales its matrix row.
        for (row, gain) in matrix.iter_mut().zip(gains) {
            *row = row.map(|value| value * gain);
        }

        let source = Curve::new(src);
        let destination = Curve::new(dst);
        let tone = tone_curve(src, dst, &source, &destination);

        let identity = src.primaries == dst.primaries
            && src.transfer == dst.transfer
            && tone.is_none()
            && gains == [1.; 3]
            && options.display.is_none()
            && match src.transfer {
                Transfer::Pq => true,
                Transfer::Hlg => source.peak == destination.peak && source.beta == destination.beta,
                _ => source.white == destination.white,
            };

        Self {
            src: source,
            dst: destination,
            matrix,
            tone,
            identity,
        }
    }

    /// True when `pixel` returns its input unchanged.
    pub fn is_identity(&self) -> bool {
        self.identity
    }

    /// Linear-light RGB coefficients before tone and gamut mapping.
    pub fn linear_matrix(&self) -> [[f32; 3]; 3] {
        self.matrix
    }

    fn map_light(&self, rgb: Rgb) -> Rgb {
        let mapped = self
            .tone
            .as_ref()
            .map(|tone| tone.map(dot(self.dst.luminance_weights, rgb)));
        self.map_light_with(rgb, mapped)
    }

    /// Scales `rgb` to the tone-mapped luminance `mapped`, then compresses chroma
    /// into the destination's displayable range.
    fn map_light_with(&self, mut rgb: Rgb, mapped: Option<f32>) -> Rgb {
        let mut luminance = dot(self.dst.luminance_weights, rgb);

        if let Some(mapped) = mapped {
            if luminance <= 0. {
                return [mapped; 3];
            }

            rgb = rgb.map(|component| component * mapped / luminance);
            luminance = mapped;
        }

        let peak = match self.dst.kind {
            Transfer::Pq | Transfer::Hlg => self.dst.peak,
            _ => self.dst.peak.min(self.dst.white),
        };

        if rgb.iter().all(|component| (0. ..=peak).contains(component)) {
            return rgb;
        }

        // Shorten the chroma vector toward equal-luminance neutral.
        let neutral = luminance.clamp(0., peak);
        let mut scale = 1f32;

        for component in rgb {
            if component < 0. {
                scale = scale.min(neutral / (luminance - component))
            } else if component > peak {
                scale = scale.min((peak - neutral) / (component - luminance))
            }
        }

        rgb.map(|component| (neutral + scale * (component - luminance)).clamp(0., peak))
    }

    /// Straight full-range RGB signal in and out.
    pub fn pixel(&self, rgb: Rgb) -> Rgb {
        if self.identity {
            return rgb;
        }

        let decoded = rgb.map(|signal| self.src.decode(signal.clamp(0., 1.)));
        let light = self.src.display_light(decoded);

        self.dst
            .encode_input(self.map_light(apply(self.matrix, light)))
            .map(|light| self.dst.encode(light))
    }
}

/// Fraction by which SDR sRGB content stretches toward the destination gamut.
fn vividness_stretch(src: &ColorDescription, options: Options) -> f32 {
    let relative_srgb = src.primaries == Primaries::Srgb
        && matches!(
            src.transfer,
            Transfer::Gamma22 | Transfer::Srgb | Transfer::Linear
        );
    if relative_srgb {
        options.vividness.clamp(0., 1.)
    } else {
        0.
    }
}

/// Largest negative entry treated as noise around zero; profile colorants carry four digits.
const ROUNDING_NOISE: f32 = 2e-3;

/// Scales each row to sum to one, so source white stays the destination white.
/// Entries that are zero up to rounding become exactly zero.
fn normalize_rows(matrix: &mut Matrix) {
    for row in matrix.iter_mut() {
        for value in row.iter_mut() {
            if *value < 0. && *value > -ROUNDING_NOISE {
                *value = 0.;
            }
        }

        let sum: f32 = row.iter().sum();

        if sum > 0. {
            *row = row.map(|value| value / sum);
        }
    }
}

/// Moves each matrix entry `stretch` of the way toward the identity matrix.
fn stretch_toward_identity(matrix: &mut Matrix, stretch: f32) {
    for (row, target_row) in matrix.iter_mut().zip(ID) {
        for (value, target) in row.iter_mut().zip(target_row) {
            *value += (target - *value) * stretch;
        }
    }
}

/// Builds the highlight roll-off when the source content peak exceeds the destination peak.
/// Content peak prefers MaxCLL, then a valid mastering display, then the source peak.
fn tone_curve(
    src: &ColorDescription,
    dst: &ColorDescription,
    source: &Curve,
    destination: &Curve,
) -> Option<Eetf> {
    let mastering = src.mastering.filter(|display| {
        display.max.is_finite()
            && display.min >= 0.
            && display.min < display.max
            && display.max <= PQ_PEAK
    });
    let source_black = mastering.map_or(src.luminance.min, |display| display.min);
    let content_peak = src
        .luminance
        .max_cll
        .filter(|max_cll| max_cll.is_finite() && *max_cll > source_black)
        .unwrap_or_else(|| mastering.map_or(source.peak, |display| display.max))
        .min(PQ_PEAK);

    (src != dst && content_peak > destination.peak).then(|| {
        Eetf::new(
            source_black,
            content_peak,
            dst.luminance.min,
            destination.peak,
        )
    })
}
