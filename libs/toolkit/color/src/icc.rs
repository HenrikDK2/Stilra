//! ICC display profiles (v2 and v4): the colorimetry of an RGB display.
//!
//! Matrix/TRC or multidimensional device/PCS tables for relative display correction.
//!
//! ```text
//! use stilra_color::IccProfile;
//!
//! assert!(IccProfile::parse(b"not a profile").is_err());
//! ```

mod bytes;
mod curve;
mod lut;
mod pipeline;

use crate::Primaries;
use crate::matrix::{D65, adaptation, apply, basis, mul, try_inverse, xyz};
use bytes::{Bytes, IccError};
use curve::Trc;
use lut::Lut;
use pipeline::Pipeline;

const HEADER_SIZE: usize = 128;
const TAG_ENTRY_SIZE: usize = 12;
const MAX_TAGS: u32 = 1000;

/// XYZ of the PCS illuminant (D50), per the ICC specification.
pub(crate) const PCS_WHITE: [f32; 3] = [0.9642, 1., 0.8249];

/// Samples of each channel's tone response curve.
const RESPONSE_SAMPLES: usize = 256;

/// Parsed display colorimetry and optional three-channel correction grids.
#[derive(Clone, Debug, PartialEq)]
pub struct IccProfile {
    primaries: Primaries,
    /// Per channel: device signal (sample index over 0..=1) to relative light.
    response: [Vec<f32>; 3],
    pipeline: Option<Pipeline>,
}

impl IccProfile {
    /// Reads an RGB display profile. Rejects other color spaces, other tag
    /// layouts and profiles without colorants or an `A2B0` table.
    pub fn parse(data: &[u8]) -> Result<Self, IccError> {
        let bytes = Bytes::new(data);

        if bytes.slice(36, 4)? != b"acsp" {
            return Err(IccError("not an ICC profile"));
        }

        if bytes.slice(16, 4)? != b"RGB " {
            return Err(IccError("not an RGB profile"));
        }

        let lab = match bytes.slice(20, 4)? {
            b"XYZ " => false,
            b"Lab " => true,
            _ => return Err(IccError("unknown profile connection space")),
        };

        let forward = lut_tag(&bytes, *b"A2B0", lab, false)?;
        let reverse = lut_tag(&bytes, *b"B2A0", lab, true)?;

        let colorants = if let Some(colorants) = tag_colorants(&bytes) {
            colorants
        } else if let Some(forward) = &forward {
            crate::matrix::ID.map(|device| forward.to_xyz(device))
        } else if reverse.is_some() {
            let (rgb_to_xyz, white) = basis(Primaries::Srgb);
            let d50 = mul(adaptation(white, PCS_WHITE), rgb_to_xyz);
            std::array::from_fn(|column| d50.map(|row| row[column]))
        } else {
            return Err(IccError("missing colorants and LUT"));
        };

        let primaries = primaries_of(colorants)?;
        let response = forward
            .as_ref()
            .map(|lut| lut_response(lut, colorants))
            .or_else(|| matrix_response(&bytes))
            .unwrap_or_else(gamma22_response);
        let pipeline = (forward.is_some() || reverse.is_some())
            .then(|| Pipeline::new(forward.as_ref(), reverse.as_ref(), colorants, &response));

        Ok(Self {
            primaries,
            response,
            pipeline,
        })
    }

    /// Whether device conversion needs a three-channel table.
    pub fn has_lut(&self) -> bool {
        self.pipeline.is_some()
    }

    /// Trilinear grid in RGB order, with blue varying fastest.
    pub(crate) fn lut_grid(&self, hdr: bool) -> Option<(usize, &[[f32; 3]])> {
        let pipeline = self.pipeline.as_ref()?;
        let grid = if hdr { &pipeline.hdr } else { &pipeline.sdr };

        Some((grid.grid[0], grid.nodes.as_chunks::<3>().0))
    }

    /// Corrects display RGB in gamma 2.2 signal space. HDR retains its PQ
    /// transfer by applying only the multidimensional residual of the ICC LUT.
    pub fn correct_rgb(&self, rgb: [f32; 3], hdr: bool) -> [f32; 3] {
        self.pipeline.as_ref().map_or(rgb, |pipeline| {
            if hdr {
                pipeline.hdr.sample(rgb)
            } else {
                pipeline.sdr.sample(rgb)
            }
        })
    }

    /// Correction from gamma 2.2 signal codes to device codes, one table per channel.
    ///
    /// Content is gamma 2.2 encoded; the display answers with the profile's tone
    /// response, so each code maps to the device code that shows the same light.
    /// `None` when the response already equals gamma 2.2 within one code.
    pub fn gamma22_correction(&self) -> Option<[[u8; 256]; 3]> {
        let tables: [[u8; 256]; 3] = std::array::from_fn(|channel| {
            let response = &self.response[channel];

            std::array::from_fn(|code| {
                let light = gamma22_light(code as f32 / 255.);
                let device = invert_response(response, light);

                (device * 255.).round() as u8
            })
        });

        let identity = tables.iter().all(|table| {
            table
                .iter()
                .enumerate()
                .all(|(code, &value)| value.abs_diff(code as u8) <= 1)
        });

        (!identity).then_some(tables)
    }

    /// Display primaries with the D65 white point.
    pub fn primaries(&self) -> Primaries {
        self.primaries
    }
}

fn lut_tag(
    bytes: &Bytes<'_>,
    signature: [u8; 4],
    lab: bool,
    reverse: bool,
) -> Result<Option<Lut>, IccError> {
    match find_tag(bytes, signature) {
        Ok(tag) => Lut::parse(tag, lab, reverse).map(Some),
        Err(IccError("missing tag")) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Offset and size of the tag `signature`.
fn find_tag<'a>(bytes: &Bytes<'a>, signature: [u8; 4]) -> Result<Bytes<'a>, IccError> {
    let count = bytes.u32(HEADER_SIZE)?;

    if count > MAX_TAGS {
        return Err(IccError("too many tags"));
    }

    for index in 0..count as usize {
        let entry = HEADER_SIZE + 4 + index * TAG_ENTRY_SIZE;

        if bytes.slice(entry, 4)? == signature {
            let offset = bytes.u32(entry + 4)? as usize;
            let size = bytes.u32(entry + 8)? as usize;

            return bytes.sub(offset, size);
        }
    }

    Err(IccError("missing tag"))
}

/// Colorant XYZ values (D50-adapted) of a matrix/TRC profile.
fn tag_colorants(bytes: &Bytes<'_>) -> Option<[[f32; 3]; 3]> {
    let read = |signature| {
        let tag = find_tag(bytes, signature).ok()?;

        (tag.slice(0, 4).ok()? == b"XYZ ")
            .then(|| tag.xyz(8).ok())
            .flatten()
    };

    Some([read(*b"rXYZ")?, read(*b"gXYZ")?, read(*b"bXYZ")?])
}

/// Primaries and D65 white from D50-adapted colorants.
fn primaries_of(colorants: [[f32; 3]; 3]) -> Result<Primaries, IccError> {
    let d50_to_d65 = adaptation(PCS_WHITE, xyz(D65));

    let chromaticity = |colorant: [f32; 3]| {
        let [x, y, z] = apply(d50_to_d65, colorant);
        let sum = x + y + z;

        (sum > 0. && sum.is_finite()).then_some([x / sum, y / sum])
    };

    let [red, green, blue] = colorants.map(chromaticity);
    let (Some(red), Some(green), Some(blue)) = (red, green, blue) else {
        return Err(IccError("degenerate colorants"));
    };

    let axes = [red, green, blue].map(xyz);

    if try_inverse(axes).is_none() {
        return Err(IccError("degenerate colorants"));
    }

    Ok(Primaries::Custom([red, green, blue, D65]))
}

/// Per-channel response of a matrix/TRC profile; `None` without `rTRC`, `gTRC`, `bTRC`.
fn matrix_response(bytes: &Bytes<'_>) -> Option<[Vec<f32>; 3]> {
    let read = |signature| {
        let tag = find_tag(bytes, signature).ok()?;

        Trc::parse(tag).ok().map(|(curve, _)| curve)
    };

    let curves = [read(*b"rTRC")?, read(*b"gTRC")?, read(*b"bTRC")?];

    Some(curves.map(|curve| sample(|signal| curve.eval(signal))))
}

/// Response of a LUT profile along each primary: luminance of the ramp over its peak.
fn lut_response(lut: &Lut, colorants: [[f32; 3]; 3]) -> [Vec<f32>; 3] {
    std::array::from_fn(|channel| {
        let black = lut.to_xyz([0.; 3])[1];
        let peak = (colorants[channel][1] - black).max(f32::EPSILON);

        sample(|signal| {
            let mut device = [0.; 3];
            device[channel] = signal;

            ((lut.to_xyz(device)[1] - black) / peak).clamp(0., 1.)
        })
    })
}

/// Response of a display that already follows gamma 2.2.
fn gamma22_response() -> [Vec<f32>; 3] {
    std::array::from_fn(|_| sample(gamma22_light))
}

fn sample(response: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut values: Vec<f32> = (0..RESPONSE_SAMPLES)
        .map(|index| response(index as f32 / (RESPONSE_SAMPLES - 1) as f32))
        .collect();

    // Inversion needs a non-decreasing curve; measured data can wobble.
    for index in 1..values.len() {
        values[index] = values[index].max(values[index - 1]);
    }

    values
}

fn gamma22_light(signal: f32) -> f32 {
    signal.powf(2.2)
}

/// Device signal in 0..=1 whose response is `light`.
fn invert_response(response: &[f32], light: f32) -> f32 {
    let above = response.partition_point(|&value| value < light);

    if above == 0 {
        return 0.;
    }

    if above >= response.len() {
        return 1.;
    }

    let (low, high) = (response[above - 1], response[above]);

    let fraction = if high > low {
        (light - low) / (high - low)
    } else {
        0.
    };

    ((above - 1) as f32 + fraction) / (response.len() - 1) as f32
}
