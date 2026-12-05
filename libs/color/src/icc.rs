//! ICC display profiles (v2 and v4): the colorimetry of an RGB display.
//!
//! Matrix/TRC profiles give their colorants directly; LUT profiles (`A2B0`:
//! `mft1`, `mft2`, `mAB `) are sampled at the device primaries. The result is
//! the display's primaries, which `Options::display` uses to correct output.
//!
//! ```
//! use stilra_color::IccProfile;
//!
//! assert!(IccProfile::parse(b"not a profile").is_err());
//! ```

mod bytes;
mod curve;
mod lut;

use crate::Primaries;
use crate::matrix::{D65, adaptation, apply, xyz};
use bytes::{Bytes, IccError};
use lut::Lut;

const HEADER_SIZE: usize = 128;
const TAG_ENTRY_SIZE: usize = 12;
const MAX_TAGS: u32 = 1000;

/// XYZ of the PCS illuminant (D50), per the ICC specification.
pub(crate) const PCS_WHITE: [f32; 3] = [0.9642, 1., 0.8249];

/// Parsed display profile reduced to its primaries.
#[derive(Clone, Debug, PartialEq)]
pub struct IccProfile {
    primaries: Primaries,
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

        let colorants = match tag_colorants(&bytes) {
            Some(colorants) => colorants,
            None => {
                let tag = find_tag(&bytes, *b"A2B0")?;
                let lut = Lut::parse(tag, lab)?;

                [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]].map(|device| lut.to_xyz(device))
            }
        };

        Ok(Self {
            primaries: primaries_of(colorants)?,
        })
    }

    /// Display primaries with the D65 white point.
    pub fn primaries(&self) -> Primaries {
        self.primaries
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

        (sum > 0. && sum.is_finite()).then(|| [x / sum, y / sum])
    };

    let [red, green, blue] = colorants.map(chromaticity);
    let (Some(red), Some(green), Some(blue)) = (red, green, blue) else {
        return Err(IccError("degenerate colorants"));
    };

    Ok(Primaries::Custom([red, green, blue, D65]))
}
