/// SDR reference white in cd/m², per ITU-R BT.2408.
const SDR_REFERENCE_WHITE: f32 = 203.;

/// RGB primaries and white point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Primaries {
    Srgb,
    DisplayP3,
    Bt2020,
    /// Red, green, blue and white xy pairs.
    Custom([[f32; 2]; 4]),
}

/// Transfer function between signal and light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    Gamma22,
    Srgb,
    Pq,
    Hlg,
    Linear,
}

/// Display luminances in cd/m².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Luminance {
    /// Diffuse white; relative transfers map signal 1.0 here.
    pub reference_white: f32,
    /// Black level.
    pub min: f32,
    /// Peak luminance.
    pub max: f32,
    /// Content light level of the brightest pixel, when known.
    pub max_cll: Option<f32>,
    /// Content light level of the brightest frame average, when known.
    pub max_fall: Option<f32>,
}

/// Mastering display color volume, with black and peak luminance in cd/m².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MasteringDisplay {
    pub primaries: Primaries,
    pub min: f32,
    pub max: f32,
}

/// Full description of a surface or output color space.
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
                reference_white: SDR_REFERENCE_WHITE,
                min: 0.,
                max: SDR_REFERENCE_WHITE,
                max_cll: None,
                max_fall: None,
            },
        }
    }
}

impl ColorDescription {
    /// What an undescribed half-float buffer shows (scRGB): linear light in
    /// BT.709 primaries with 1.0 at 80 cd/m² and an extended range above it.
    ///
    /// ```text
    /// use stilra_color::{ColorDescription, Transfer};
    /// assert_eq!(ColorDescription::scrgb().transfer, Transfer::Linear);
    /// assert_eq!(ColorDescription::scrgb().luminance.reference_white, 80.);
    /// ```
    pub fn scrgb() -> Self {
        Self {
            primaries: Primaries::Srgb,
            transfer: Transfer::Linear,
            luminance: Luminance {
                reference_white: 80.,
                min: 0.,
                max: 1000.,
                max_cll: None,
                max_fall: None,
            },
            mastering: None,
        }
    }

    /// Anchor relative RGB to the output reference white while preserving the
    /// primary volume's black and peak ratios. HDR transfers and explicit
    /// mastering and content light levels retain their declared luminances.
    ///
    /// ```text
    /// use stilra_color::ColorDescription;
    /// let output = ColorDescription::default().with_reference_white(100.);
    /// assert_eq!(output.luminance.reference_white, 100.);
    /// ```
    pub fn with_reference_white(mut self, white: f32) -> Self {
        if matches!(
            self.transfer,
            Transfer::Linear | Transfer::Gamma22 | Transfer::Srgb
        ) {
            let luminance = &mut self.luminance;
            luminance.min = luminance.min / luminance.reference_white * white;
            luminance.max = luminance.max / luminance.reference_white * white;
            luminance.reference_white = white;
        }

        self
    }

    /// Whether relative RGB can enter the standard SDR scene unchanged.
    ///
    /// ```text
    /// use stilra_color::ColorDescription;
    /// assert!(ColorDescription::default().is_sdr_passthrough());
    /// ```
    pub fn is_sdr_passthrough(&self) -> bool {
        self.primaries == Primaries::Srgb
            && self.transfer == Transfer::Gamma22
            && self.luminance.max <= self.luminance.reference_white
            && self
                .luminance
                .max_cll
                .is_none_or(|peak| peak <= SDR_REFERENCE_WHITE)
            && self
                .mastering
                .is_none_or(|display| display.max <= SDR_REFERENCE_WHITE)
    }
}

/// Conversion preferences that are not part of either color description.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    /// SDR gamut stretch as a fraction from 0 (colorimetric) to 1 (100%).
    pub vividness: f32,
    /// Color temperature in kelvin that the output white shifts to; `None` leaves it neutral.
    pub temperature: Option<f32>,
    /// Measured primaries of the physical display (ICC profile). Output light in the
    /// destination primaries is re-expressed in them; white stays white.
    pub display: Option<Primaries>,
    /// Red, green, blue and white xy of the panel. SDR content in sRGB primaries
    /// (untagged or sRGB-tagged) is then expressed as the panel shows it in its own
    /// SDR mode: signal primaries and white are the panel's, with no chromatic
    /// adaptation and no vividness stretch. Ignored when `display` is set.
    pub native: Option<[[f32; 2]; 4]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrgb_is_linear_bt709_with_white_at_80_nits() {
        let scrgb = ColorDescription::scrgb();

        assert_eq!(scrgb.transfer, Transfer::Linear);
        assert_eq!(scrgb.primaries, Primaries::Srgb);
        assert_eq!(scrgb.luminance.reference_white, 80.);
        assert!(scrgb.luminance.max > scrgb.luminance.reference_white);
    }
}
