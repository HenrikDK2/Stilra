#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Primaries {
    Srgb,
    DisplayP3,
    Bt2020,
    /// Red, green, blue and white xy pairs.
    Custom([[f32; 2]; 4]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    Gamma22,
    Srgb,
    Pq,
    Hlg,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Luminance {
    pub reference_white: f32,
    pub min: f32,
    pub max: f32,
    pub max_cll: Option<f32>,
    pub max_fall: Option<f32>,
}

/// Mastering display color volume, with black and peak luminance in cd/m².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MasteringDisplay {
    pub primaries: Primaries,
    pub min: f32,
    pub max: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorDescription {
    pub primaries: Primaries,
    pub transfer: Transfer,
    pub luminance: Luminance,
    pub mastering: Option<MasteringDisplay>,
}

impl Default for ColorDescription {
    fn default() -> Self {
        Self {
            mastering: None,
            primaries: Primaries::Srgb,
            transfer: Transfer::Gamma22,
            luminance: Luminance {
                reference_white: 203.,
                min: 0.,
                max: 203.,
                max_cll: None,
                max_fall: None,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// SDR gamut stretch as a fraction from 0 (colorimetric) to 1 (100%).
    pub vividness: f32,
}
