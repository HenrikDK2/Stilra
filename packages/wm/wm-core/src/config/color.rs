//! Output color tuning read from the `output` block.

mod night;

pub use night::{Moment, NightLight, Phase, TimeOfYear};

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
}

impl Default for ColorTuning {
    fn default() -> Self {
        Self {
            reference_white: None,
            vividness: 0,
            brightness: 100,
            night: None,
            icc: None,
        }
    }
}
