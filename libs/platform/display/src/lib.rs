//! Pure display capability decoding. Timing dimensions and blanking are per frame.
//!
//! [`parse`] decodes an EDID 1.3/1.4 base block (VESA E-EDID Release A, Revision 2)
//! and its CTA-861 and DisplayID extension blocks into [`Capabilities`]. Every
//! decoded value records the block that reported it.
//!
//! ```
//! use stilra_display::{Capabilities, Overrides};
//!
//! fn configure(edid: &[u8]) -> Result<Capabilities, stilra_display::Error> {
//!     let mut display = stilra_display::parse(edid)?;
//!     display.apply(&Overrides {
//!         reference_white_nits: Some(203.0),
//!         ..Overrides::default()
//!     })?;
//!     Ok(display)
//! }
//! ```
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap"
    )
)]

mod cta;
mod displayid;
mod edid;
mod gamut;
mod identity;
#[cfg(test)]
mod identity_tests;
mod metadata;
mod model;
#[cfg(test)]
mod parse_tests;
mod timings;

pub use cta::{Colorimetry, Hdr, VideoCapability, Vrr, VrrKind};
pub use displayid::{DynamicRange, Luminance};
pub use gamut::native_gamut;
pub use identity::{
    EdidIdentity, MAX_STATE_BYTES, MonitorId, MonitorState, MonitorStateError, WhiteInputs,
};
pub use metadata::{
    DEFAULT_WHITE_NITS, Eotf, Mastering, Overrides, VrrPolicy, WhiteSource, hdr_output_metadata,
    resolve_reference_white, resolve_white,
};

pub use model::{Range, RangeSource, Row, TABLE, lookup};

/// Block that reported a capability, or a user override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Edid,
    Cta,
    DisplayId,
    Override,
}

/// Decoded value tagged with the block that reported it.
#[derive(Clone, Debug)]
pub struct Field<T> {
    pub value: T,
    pub source: Source,
}

impl Source {
    fn field<T>(self, value: T) -> Field<T> {
        Field {
            value,
            source: self,
        }
    }
}

/// One video timing. Interlaced timings store full-frame height and blanking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub width: u32,
    pub height: u32,
    pub hblank: u32,
    pub vblank: u32,
    pub clock_khz: u32,
    pub interlaced: bool,
}

impl Timing {
    pub fn refresh_hz(self) -> f64 {
        // An interlaced frame scans two fields, so it refreshes twice per frame.
        let hz_per_khz = if self.interlaced { 2000. } else { 1000. };
        let pixels_per_frame = (f64::from(self.width) + f64::from(self.hblank))
            * (f64::from(self.height) + f64::from(self.vblank));

        f64::from(self.clock_khz) * hz_per_khz / pixels_per_frame
    }
}

/// A timing with every block that listed it and every block that prefers it.
#[derive(Clone, Debug)]
pub struct Mode {
    pub timing: Timing,
    pub sources: Vec<Source>,
    pub preferred_by: Vec<Source>,
}

pub type Xy = [f64; 2];

/// Red, green, blue and white, in CIE 1931 xy.
pub type Primaries = [Xy; 4];

/// Display range limits descriptor: inclusive `[min, max]` pairs.
#[derive(Clone, Debug)]
pub struct RangeLimits {
    pub vertical_hz: [u16; 2],
    pub horizontal_khz: [u16; 2],
    pub max_clock_mhz: u16,
}

/// Everything decoded from one EDID, merged across its blocks.
///
/// Later blocks overwrite single-valued fields reported by earlier ones.
/// `modes` holds each distinct timing once, sorted by width, height and
/// refresh rate, largest first. `unsupported` lists descriptor, block and
/// extension tags the decoder skipped.
#[derive(Clone, Debug, Default)]
pub struct Capabilities {
    pub manufacturer: Option<Field<String>>,
    pub product: Option<Field<u16>>,
    pub serial: Option<Field<u32>>,
    pub serial_text: Option<Field<String>>,
    pub name: Option<Field<String>>,
    pub size_mm: Option<Field<[f64; 2]>>,
    pub primaries: Option<Field<Primaries>>,
    pub max_bpc: Option<Field<u8>>,
    pub limits: Option<Field<RangeLimits>>,
    pub hdr: Hdr,
    pub reference_white_nits: Option<Field<f64>>,
    pub vrr_policy: Option<Field<VrrPolicy>>,
    pub vrr: Option<Field<Vrr>>,
    pub allm: Option<Field<bool>>,
    pub colorimetry: Option<Field<Colorimetry>>,
    pub video_capability: Option<Field<VideoCapability>>,
    pub vics: Vec<Field<u8>>,
    pub displayid_luminance: Option<Field<displayid::Luminance>>,
    pub dynamic_range: Option<Field<displayid::DynamicRange>>,
    pub modes: Vec<Mode>,
    pub unsupported: Vec<Field<u8>>,
}

pub type Error = &'static str;

/// Length of every EDID block, base or extension.
const EDID_BLOCK_LEN: usize = 128;

/// Extension block tag of a CTA-861 extension (CTA-861-H).
const CTA_EXTENSION_TAG: u8 = 0x02;

/// Extension block tag of a DisplayID extension (DisplayID 2.0).
const DISPLAYID_EXTENSION_TAG: u8 = 0x70;

/// Little-endian `u16` at `offset`.
fn le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

/// True when the bytes sum to zero modulo 256, the EDID checksum rule.
fn checksum(bytes: &[u8]) -> bool {
    let sum = bytes
        .iter()
        .fold(0u8, |total, byte| total.wrapping_add(*byte));

    sum == 0
}

impl Capabilities {
    /// Records `timing` from `source`, merging with an identical known timing.
    fn add_mode(&mut self, timing: Timing, source: Source, preferred: bool) {
        let Some(mode) = self.modes.iter_mut().find(|mode| mode.timing == timing) else {
            self.modes.push(Mode {
                timing,
                sources: vec![source],
                preferred_by: if preferred { vec![source] } else { vec![] },
            });
            return;
        };

        if !mode.sources.contains(&source) {
            mode.sources.push(source)
        }

        if preferred && !mode.preferred_by.contains(&source) {
            mode.preferred_by.push(source)
        }
    }
}

/// Decodes a whole EDID: validated base block, then each extension block in order.
pub fn parse(bytes: &[u8]) -> Result<Capabilities, Error> {
    let base = edid::validate(bytes)?;
    let mut capabilities = edid::parse_base(base)?;

    parse_extensions(&mut capabilities, &bytes[EDID_BLOCK_LEN..]);
    sort_modes(&mut capabilities.modes);

    Ok(capabilities)
}

/// Extensions are optional: a bad checksum, a short block count or a block that
/// fails to decode drops only that block; the base block and earlier blocks stay.
fn parse_extensions(capabilities: &mut Capabilities, extensions: &[u8]) {
    for extension in extensions.as_chunks::<EDID_BLOCK_LEN>().0 {
        if !checksum(extension) {
            continue;
        }

        let mut staged = capabilities.clone();

        let result = match extension[0] {
            CTA_EXTENSION_TAG => cta::parse(&mut staged, extension),
            DISPLAYID_EXTENSION_TAG => displayid::parse(&mut staged, extension),
            tag => {
                staged.unsupported.push(Source::Edid.field(tag));
                Ok(())
            }
        };

        if result.is_ok() {
            *capabilities = staged;
        }
    }
}

/// Largest width first, then largest height, then highest refresh rate.
/// The sort is stable, so equal modes keep their discovery order.
fn sort_modes(modes: &mut [Mode]) {
    modes.sort_by(|first, second| {
        let first = first.timing;
        let second = second.timing;

        second
            .width
            .cmp(&first.width)
            .then(second.height.cmp(&first.height))
            .then_with(|| second.refresh_hz().total_cmp(&first.refresh_hz()))
    });
}
