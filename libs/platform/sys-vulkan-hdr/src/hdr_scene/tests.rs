//! Pure-CPU unit tests for unified HDR scene parameter validation, dither flag
//! selection, opacity sanitization, and active SDR capture transform checks.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::HdrSceneParams;
use crate::shaders::{Color, HDR_FLAG_DITHER, HDR_FLAG_PASSTHROUGH};
use crate::vk::canvas::Area;
use crate::vk::hdr_capture::require_sdr_capture_color;
use crate::vk::readback::CapturePlanes;
use std::io::ErrorKind;
use stilra_sys_vulkan_resources::hdr_params::{
    color_quad_opacity, hdr_blit_flags, validate_params,
};

fn valid_params() -> HdrSceneParams {
    HdrSceneParams {
        peak_comp: 1000.0,
        sdr_white_g22: (203.0_f32 / 1000.0).powf(1.0 / 2.2),
        sdr_to_hdr: [
            [0.203, 0.0, 0.0, 0.2627],
            [0.0, 0.203, 0.0, 0.6780],
            [0.0, 0.0, 0.203, 0.0593],
        ],
    }
}

fn dummy_color() -> Color {
    Color {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
        src: [1000.0, 1000.0, 1.0, 0.0],
        dst: [203.0, 203.0, 1.0, 0.0],
        src_y: [0.2627, 0.6780, 0.0593],
        src_tf: 3,
        dst_y: [0.2627, 0.6780, 0.0593],
        dst_tf: 3,
        tone: [0.0; 4],
    }
}

#[test]
fn validate_params_accepts_valid_and_rejects_non_finite_matrix() {
    assert!(validate_params(valid_params()).is_ok());

    let mut zero_peak = valid_params();
    zero_peak.peak_comp = 0.0;
    assert!(validate_params(zero_peak).is_err());

    let mut neg_white = valid_params();
    neg_white.sdr_white_g22 = -0.01;
    assert!(validate_params(neg_white).is_err());

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut p = valid_params();
        p.sdr_to_hdr[2][3] = bad;
        assert!(validate_params(p).is_err());
    }
}

#[test]
fn color_quad_opacity_clamps_finite_and_rejects_non_finite() {
    assert_eq!(color_quad_opacity(-0.5).unwrap(), 0.0);
    assert_eq!(color_quad_opacity(0.5).unwrap(), 0.5);
    assert_eq!(color_quad_opacity(1.5).unwrap(), 1.0);

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let err = color_quad_opacity(bad).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
    }
}

#[test]
fn hdr_blit_flags_dither_full_opacity_sdr_but_never_passthrough() {
    assert_eq!(hdr_blit_flags(false, 1.0), HDR_FLAG_DITHER);
    assert_eq!(hdr_blit_flags(false, 0.5), 0);
    assert_eq!(hdr_blit_flags(false, f32::NAN), 0);
    assert_eq!(hdr_blit_flags(true, 1.0), HDR_FLAG_PASSTHROUGH);
    assert_eq!(hdr_blit_flags(true, 0.5), HDR_FLAG_PASSTHROUGH);
}

#[test]
fn require_sdr_capture_color_rejects_missing_transform_when_scene_active() {
    let area = Area {
        x: 0,
        y: 0,
        width: 16,
        height: 16,
    };
    let color = dummy_color();

    assert!(
        require_sdr_capture_color(CapturePlanes::Disabled, Some(area), None)
            .unwrap()
            .is_none()
    );
    assert!(
        require_sdr_capture_color(CapturePlanes::Scene, None, None)
            .unwrap()
            .is_none()
    );

    for planes in [CapturePlanes::Scene, CapturePlanes::SceneAndPq] {
        let err = require_sdr_capture_color(planes, Some(area), None)
            .err()
            .expect("missing sdr_capture must fail");
        assert_eq!(err.kind(), ErrorKind::InvalidInput);

        let (got_color, got_area) = require_sdr_capture_color(planes, Some(area), Some(&color))
            .unwrap()
            .expect("capture transform accepted");
        assert_eq!(got_color.dst_tf, color.dst_tf);
        assert_eq!(got_area.width, area.width);
    }
}

#[test]
fn validate_extent_rejects_zero_dimensions_and_accepts_positive_sizes() {
    use crate::vk::canvas::validate_extent;

    assert!(validate_extent(0, 16).is_err());
    assert!(validate_extent(16, 0).is_err());
    assert!(validate_extent(0, 0).is_err());

    let extent = validate_extent(3440, 1440).unwrap();
    assert_eq!((extent.width, extent.height), (3440, 1440));
}
