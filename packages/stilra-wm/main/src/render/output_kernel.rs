//! SDR frame to BT.2020 PQ conversion kernels and their options.
use stilra_color::{ColorDescription, Options, Primaries, SdrPqRows, Transfer, Transform};
use wm_core::config::ColorTuning;

/// Why the sRGB path replaced a native gamut the SDR frame kernel cannot use.
const UNUSABLE: &str = "native gamut unusable";

/// SDR frame rows for `options`. A native gamut the fast SDR path cannot take is dropped
/// from `native` too, so the GPU frame transform, HDR surface conversions and status pick
/// the same sRGB gamut as these rows.
pub(super) fn kernel(
    white: u16,
    options: Options,
    native: &mut Result<[[f32; 2]; 4], &'static str>,
) -> SdrPqRows {
    try_kernel(white, options)
        .or_else(|| {
            stilra_log::warn!("hdr", "native SDR gamut unusable, using sRGB");

            if options.native.is_some() {
                *native = Err(UNUSABLE);
            }

            try_kernel(
                white,
                Options {
                    native: None,
                    ..options
                },
            )
        })
        .expect("SDR fits the BT.2020 PQ output")
}

/// `None` when the options leave the fast SDR path, e.g. a display gamut narrower than sRGB.
pub(super) fn try_kernel(white: u16, options: Options) -> Option<SdrPqRows> {
    sdr_transform(white, options)
        .sdr_pq_rows()
        .map(|rows| rows.with_kernel(stilra_sys_pixels::color::sdr))
}

/// SDR frame at reference white `white` to the BT.2020 PQ output signal.
pub(super) fn sdr_transform(white: u16, options: Options) -> Transform {
    let mut src = ColorDescription::default();
    src.luminance.reference_white = f32::from(white);
    src.luminance.max = f32::from(white);
    let mut dst = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..src
    };

    dst.luminance.max = 10000.;

    Transform::new(&src, &dst, options)
}

/// `native`, or `srgb (reason)` when the panel gamut is not in force.
pub(crate) fn gamut_text(native: &Result<[[f32; 2]; 4], &'static str>) -> String {
    match native {
        Ok(_) => "native".into(),
        Err(reason) => format!("srgb ({reason})"),
    }
}

/// Conversion preferences from the tuning and the night light temperature.
pub(super) fn options(
    tuning: &ColorTuning,
    temperature: Option<f32>,
    display: Option<Primaries>,
    native: Option<[[f32; 2]; 4]>,
) -> Options {
    Options {
        vividness: f32::from(tuning.vividness) / 100.,
        temperature,
        display,
        native,
    }
}

impl super::output_color::OutputColor {
    /// Compositing peak in cd/m² for the unified 10-bpc Gamma 2.2 HDR pass.
    /// Raising above `luminance.max` when `reference_white > max` prevents white clipping.
    pub(crate) fn hdr_peak_comp(&self) -> f32 {
        self.description
            .luminance
            .max
            .max(self.description.luminance.reference_white)
            .max(1.0)
    }

    /// Parameters of the unified 10-bpc Gamma 2.2 HDR compositing space (`1.0 = peak_comp`),
    /// preserving the exact gamut, vividness, night temperature, native gamut and display
    /// primaries of [`Self::frame_transform`].
    pub(crate) fn hdr_scene_params(&self) -> stilra_sys_vulkan::vk::HdrSceneParams {
        let frame = self.frame_transform().shader();
        let peak_comp = self.hdr_peak_comp().max(frame.src[0]);
        let white = frame.src[0].clamp(1.0, peak_comp);
        let scale = white / peak_comp;
        let sdr_to_hdr = std::array::from_fn(|row| {
            let coeff = frame.rows[row];
            [
                coeff[0] * scale,
                coeff[1] * scale,
                coeff[2] * scale,
                frame.dst_y[row],
            ]
        });

        stilra_sys_vulkan::vk::HdrSceneParams {
            peak_comp,
            sdr_white_g22: scale.powf(1.0 / 2.2),
            sdr_to_hdr,
        }
    }

    /// Color transform converting the unified Gamma 2.2 HDR scene (`1.0 = peak_comp`)
    /// back into SDR BGRA anchored to this output's `reference_white` for screen capture.
    ///
    /// Keeps `[0, W_out]` strictly 1:1 (no BT.2390 roll-off below `W_out`) and inverts
    /// the exact `3×3` SDR-to-scene matrix (primaries, night light, vividness, native
    /// gamut) so SDR pixels round-trip back to their original values while highlights
    /// above `W_out` clip cleanly at SDR white.
    pub(crate) fn sdr_capture_color(&self) -> stilra_sys_vulkan::shaders::Color {
        let frame = self.frame_transform().shader();
        let peak_comp = self.hdr_peak_comp().max(frame.src[0]);
        let white = frame.src[0].clamp(1.0, peak_comp);
        let hdr_scene_desc = ColorDescription {
            primaries: self.options().display.unwrap_or(Primaries::Bt2020),
            transfer: Transfer::Gamma22,
            luminance: stilra_color::Luminance {
                reference_white: white,
                min: 0.0,
                max: white,
                max_cll: None,
                max_fall: None,
            },
            mastering: None,
        };
        let sdr_dst = ColorDescription::default().with_reference_white(white);
        let transform = Transform::new(&hdr_scene_desc, &sdr_dst, Options::default());
        let mut color = crate::gpu::hdr_scene::shader_color(&transform, true);
        color.src[0] = peak_comp;
        color.src[1] = peak_comp;
        color.tone = [0.0; 4];

        let fwd =
            std::array::from_fn(|row| [frame.rows[row][0], frame.rows[row][1], frame.rows[row][2]]);
        if let Some(inv) = invert_3x3(fwd) {
            for row in 0..3 {
                color.rows[row] = [inv[row][0], inv[row][1], inv[row][2], 0.0];
            }
        }

        color
    }

    /// Push constants for painting a color-managed or HDR surface directly into the
    /// unified Gamma 2.2 HDR scene via `Paint::color_quad`.
    pub(crate) fn hdr_quad_color(
        &self,
        source: &ColorDescription,
        copy: bool,
        opaque: bool,
    ) -> stilra_sys_vulkan::shaders::Color {
        let mut color =
            crate::gpu::hdr_scene::shader_color(&self.surface_transform(source, copy), opaque);
        color.dst[1] = self.hdr_peak_comp();
        color
    }
}

fn invert_3x3(matrix: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let m = matrix.map(|row| row.map(f64::from));
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = m[1][2] * m[2][0] - m[1][0] * m[2][2];
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
    let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
    if !det.is_finite() || det.abs() < 1e-6 {
        return None;
    }

    let inv_det = 1.0 / det;
    let c10 = m[0][2] * m[2][1] - m[0][1] * m[2][2];
    let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
    let c12 = m[0][1] * m[2][0] - m[0][0] * m[2][1];
    let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
    let c21 = m[0][2] * m[1][0] - m[0][0] * m[1][2];
    let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];

    Some([
        [
            (c00 * inv_det) as f32,
            (c10 * inv_det) as f32,
            (c20 * inv_det) as f32,
        ],
        [
            (c01 * inv_det) as f32,
            (c11 * inv_det) as f32,
            (c21 * inv_det) as f32,
        ],
        [
            (c02 * inv_det) as f32,
            (c12 * inv_det) as f32,
            (c22 * inv_det) as f32,
        ],
    ])
}

#[cfg(feature = "unit-tests")]
mod tests;
