//! Output color tuning read from the `output` block.

mod night;

pub use night::{Moment, NightLight, Phase, TimeOfYear};

/// Gamut SDR content takes on an HDR output (`sdr-gamut`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SdrGamut {
    /// The panel's own EDID primaries and white, as its SDR mode shows them: SDR
    /// content looks as in SDR mode.
    #[default]
    Native,
    /// Colorimetric sRGB in BT.2020, decoded with gamma 2.2 (KWin's default).
    Srgb,
}

/// HDR signalling policy of an output (`hdr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrMode {
    /// HDR signalling always (`on`, alias `yes`).
    On,
    /// SDR signalling until a visible surface carries HDR content; HDR while one
    /// does and for a hold time after it is gone.
    Auto,
    /// SDR signalling always (`off`, alias `no`).
    Off,
}

impl HdrMode {
    pub const WORDS: &'static str = "on, auto or off";

    /// The mode `hdr` names; `yes` and `no` are aliases of `on` and `off`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "on" | "yes" => Some(Self::On),
            "auto" => Some(Self::Auto),
            "off" | "no" => Some(Self::Off),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Auto => "auto",
            Self::Off => "off",
        }
    }
}

/// Static metadata the HDR InfoFrame carries (`hdr-metadata`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HdrMetadata {
    /// EDID primaries; mastering maximum, MaxCLL and MaxFALL are the EDID maximum
    /// frame-average luminance (the SDR white without one), as KWin.
    #[default]
    Average,
    /// MaxCLL is the output peak and MaxFALL the SDR white.
    Content,
    /// MaxCLL and MaxFALL zero: unknown.
    None,
}

impl HdrMetadata {
    /// The mode `hdr-metadata` names.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "average" => Some(Self::Average),
            "content" => Some(Self::Content),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// Tuning applied by the output color pipeline on HDR outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorTuning {
    /// SDR white in nits (`reference-white`); `None` is `auto`: the EDID frame average
    /// clamped to 200-500 nits, else 200.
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
