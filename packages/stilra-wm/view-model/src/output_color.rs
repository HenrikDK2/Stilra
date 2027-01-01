//! The running HDR output stage: its description, rows and conversions. No `State`.

use crate::{
    hdr_icc::HdrIcc,
    output_kernel::{options, sdr_transform},
};
use stilra_color::{ColorDescription, Options, Primaries, SdrPqRows, Transform};
use stilra_display::WhiteSource;
use wm_core_api::pixels::Pixels;
use wm_settings::config::ColorTuning;

pub struct OutputColor {
    pub description: ColorDescription,
    pub tuning: ColorTuning,
    /// Night light color temperature in kelvin; `None` is neutral.
    pub temperature: Option<f32>,
    /// Measured display primaries from the ICC profile.
    pub display: Option<Primaries>,
    pub icc: Option<HdrIcc>,
    pub frame_average: Option<f64>,
    pub edid_primaries: Option<stilra_display::Primaries>,
    /// Panel gamut SDR content takes, or why the sRGB path is in force.
    pub native: Result<[[f32; 2]; 4], &'static str>,
    pub white_source: WhiteSource,
    pub rows: SdrPqRows,
    pub scratch: Vec<u32>,
    pub pixels: Pixels,
}

impl OutputColor {
    #[must_use]
    pub fn needs_icc_pass(&self) -> bool {
        self.icc.is_some()
    }

    #[must_use]
    pub fn icc_grid(&self) -> Option<&std::sync::Arc<stilra_color::IccGrid>> {
        self.icc.as_ref().map(|icc| icc.correction.grid())
    }

    #[must_use]
    pub fn icc_peak(&self) -> f32 {
        self.description.luminance.max.clamp(1., 10_000.)
    }

    pub fn resize_memory(&mut self, width: i32, height: i32) {
        if let Pixels::Memory(words) = &mut self.pixels {
            std::sync::Arc::make_mut(words).resize(width as usize * height as usize, 0);
            self.scratch.resize(width as usize, 0);
        }
    }

    /// Conversion preferences of the running output, for HDR surface rows.
    #[must_use]
    pub fn options(&self) -> Options {
        options(
            &self.tuning,
            self.temperature,
            self.display,
            self.native.ok(),
        )
    }

    /// Conversion of the composed SDR frame, as the output rows apply it.
    #[must_use]
    pub fn frame_transform(&self) -> Transform {
        let white = self.description.luminance.reference_white as u16;

        sdr_transform(white, self.options())
    }

    /// Conversion of an HDR surface image drawn in output space. `copy` images
    /// already hold output signals and take no tuning.
    #[must_use]
    pub fn surface_transform(&self, source: &ColorDescription, copy: bool) -> Transform {
        if copy {
            Transform::new(&self.description, &self.description, Options::default())
        } else {
            Transform::from_surface(source, &self.description, self.options())
        }
    }

    /// Encodes XRGB8888 `input` into output codes exactly as frame pixels are,
    /// so a cursor drawn in output space matches SDR mode.
    pub fn encode(&self, input: &[u32], output: &mut [u32]) {
        self.rows.xrgb2101010(input, output);
    }

    /// Compositing peak in cd/m² for the unified 10-bpc Gamma 2.2 HDR pass.
    /// Raising above `luminance.max` when `reference_white > max` prevents white clipping.
    #[must_use]
    pub fn hdr_peak_comp(&self) -> f32 {
        self.description
            .luminance
            .max
            .max(self.description.luminance.reference_white)
            .max(1.0)
    }
}
