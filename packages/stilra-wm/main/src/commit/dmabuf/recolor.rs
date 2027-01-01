//! Lives in `wm_commit_pixels`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
use stilra_color::ColorDescription;
#[cfg(feature = "unit-tests")]
use wm_commit_dmabuf::sampled_mode::decide;
pub(crate) use wm_commit_pixels::dmabuf::recolor::capture_pixels;
pub(crate) use wm_commit_pixels::dmabuf::recolor::refresh_color;
pub(crate) use wm_commit_pixels::dmabuf::recolor::restore_color_pixels;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::dmabuf::Sampling;
#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn half_float_is_always_converted_never_scaled() {
        let sdr = ColorDescription::default();

        for format in [b"AB4H", b"XB4H"] {
            assert_eq!(decide(format, false, &sdr, true), Some(Sampling::Convert));
            let scrgb = ColorDescription::scrgb();
            assert_eq!(
                decide(format, false, &scrgb, false),
                Some(Sampling::Convert)
            );
        }
    }
}
