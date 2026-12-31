use super::{HdrSceneParams, shaders};
use std::io::{Error, ErrorKind, Result};

pub fn validate_params(params: HdrSceneParams) -> Result<()> {
    let matrix_finite = params.sdr_to_hdr.iter().flatten().all(|v| v.is_finite());
    if !params.peak_comp.is_finite()
        || params.peak_comp <= 0.0
        || !params.sdr_white_g22.is_finite()
        || params.sdr_white_g22 < 0.0
        || !matrix_finite
    {
        return Err(Error::other("invalid HDR scene parameters"));
    }
    Ok(())
}

pub fn color_quad_opacity(opacity: f32) -> Result<f32> {
    if !opacity.is_finite() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "non-finite color_quad opacity",
        ));
    }
    Ok(opacity.clamp(0.0, 1.0))
}

pub fn hdr_blit_flags(passthrough: bool, opacity: f32) -> u32 {
    let mut flags = if !passthrough && opacity >= 1.0 {
        shaders::HDR_FLAG_DITHER
    } else {
        0
    };

    if passthrough {
        flags |= shaders::HDR_FLAG_PASSTHROUGH;
    }
    flags
}
