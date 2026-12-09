//! Output color tuning read from the `output` block.

mod night;

pub use night::{Moment, NightLight, Phase, TimeOfYear};

/// Gamut SDR content takes on an HDR output (`sdr-gamut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SdrGamut {
    /// The panel's own EDID primaries and white, as its SDR mode shows them.
    #[default]
    Native,
    /// Colorimetric sRGB in BT.2020.
    Srgb,
}

/// Static metadata the HDR InfoFrame carries (`hdr-metadata`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HdrMetadata {
    /// MaxCLL is the output peak and MaxFALL the SDR white.
    #[default]
    Content,
    /// MaxCLL and MaxFALL zero: unknown.
    None,
}

/// Tuning applied by the output color pipeline on HDR outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorTuning {
    /// SDR white in nits (`reference-white`); `None` is `auto`: the EDID value, else 300.
    pub reference_white: Option<u16>,
    /// SDR gamut stretch toward the output gamut, 0 to 100 percent.
    pub vividness: u8,
    /// Reference white as a percentage of `reference-white`; HDR content is untouched.
    pub brightness: u8,
    /// Color temperature shift, absent when night light is not configured.
    pub night: Option<NightLight>,
    /// ICC profile path of the display (`icc`), `~` expanded.
    pub icc: Option<String>,
    /// SDR gamut on an HDR output (`sdr-gamut`); an ICC profile takes precedence.
    pub gamut: SdrGamut,
    /// InfoFrame content light levels (`hdr-metadata`).
    pub metadata: HdrMetadata,
}

impl Default for ColorTuning {
    fn default() -> Self {
        Self {
            reference_white: None,
            vividness: 0,
            brightness: 100,
            night: None,
            icc: None,
            gamut: SdrGamut::default(),
            metadata: HdrMetadata::default(),
        }
    }
}
