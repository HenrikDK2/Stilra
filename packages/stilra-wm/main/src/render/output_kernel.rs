//! The unified Gamma 2.2 HDR scene's conversions, in the renderer's push constant types.
use stilra_color::{ColorDescription, Options, Primaries, Transfer, Transform};

use super::output_color::OutputColor;
pub(crate) use wm_view_model::output_kernel::gamut_text;
pub(super) use wm_view_model::output_kernel::{kernel, options, try_kernel};

pub(crate) trait SceneColor {
    fn hdr_scene_params(&self) -> stilra_sys_vulkan::vk::HdrSceneParams;
    fn sdr_capture_color(&self) -> stilra_sys_vulkan::shaders::Color;
    fn hdr_quad_color(
        &self,
        source: &ColorDescription,
        copy: bool,
        opaque: bool,
    ) -> stilra_sys_vulkan::shaders::Color;
}

impl SceneColor for OutputColor {
    /// Parameters of the unified 10-bpc Gamma 2.2 HDR compositing space (`1.0 = peak_comp`),
    /// preserving the exact gamut, vividness, night temperature, native gamut and display
    /// primaries of [`OutputColor::frame_transform`].
    fn hdr_scene_params(&self) -> stilra_sys_vulkan::vk::HdrSceneParams {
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
    fn sdr_capture_color(&self) -> stilra_sys_vulkan::shaders::Color {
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
    fn hdr_quad_color(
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
