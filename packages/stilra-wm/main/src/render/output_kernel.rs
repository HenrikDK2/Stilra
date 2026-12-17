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

#[cfg(feature = "unit-tests")]
#[path = "output_kernel_tests.rs"]
mod tests;
