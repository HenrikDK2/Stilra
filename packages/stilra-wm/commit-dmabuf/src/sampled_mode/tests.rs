use super::decide;
use stilra_color::ColorDescription;
use wm_gpu_model::dmabuf::Sampling;

#[test]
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
