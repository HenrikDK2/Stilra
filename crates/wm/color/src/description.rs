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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorDescription {
    pub primaries: Primaries,
    pub transfer: Transfer,
    pub luminance: Luminance,
}
impl Default for ColorDescription {
    fn default() -> Self {
        Self {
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
    pub vividness: f32,
}
