use super::*;
use crate::{
    render::{
        hdr_surface::{
            Image,
            mirror::{Shadow, mirror},
        },
        output_color::{Settings, start_with_target},
    },
    state::PixelStorage,
};
use stilra_color::{Luminance, Primaries, Transfer, pq_decode, pq_encode};
use wm_core::{layout::Rect, pixels::Pixels};

fn pq_description() -> ColorDescription {
    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            reference_white: 203.,
            min: 0.,
            max: 10000.,
            max_cll: None,
            max_fall: None,
        },
        mastering: None,
    }
}

fn pq_gray_word(nits: f32) -> u32 {
    let code = (pq_encode(nits) * 255.).round().clamp(0., 255.) as u32;
    0xff00_0000 | code << 16 | code << 8 | code
}

#[stilra_unit::test]
fn sdr_mirror_matches_the_conversion_with_pq_kernels_attached() {
    let source = ColorDescription {
        transfer: Transfer::Pq,
        ..ColorDescription::scrgb()
    };
    let mut image = Image::new(source);
    let raw = [0x8005_0d20u32, 0xffc0_a080, 0xff84_4640, 0xff19_3f40];
    let bytes = raw.map(u32::to_le_bytes);
    image.raw = PixelStorage::new(16);
    image.raw.copy_from_slice(bytes.as_flattened());
    let mut output = PixelStorage::new(16);
    mirror(
        &mut image,
        Shadow {
            pixels: &mut output,
            solid_rows: &mut [],
            stride: 4,
            ten_bit: false,
            alpha: true,
            white: ColorDescription::default().luminance.reference_white,
        },
        Rect::new(0, 0, 4, 1),
        None,
    );

    let convert =
        Transform::from_surface(&source, &ColorDescription::default(), Options::default());
    let legacy = convert.rows().with_kernels(
        stilra_sys_pixels::color_hdr::hdr,
        stilra_sys_pixels::color_hdr::hdr_over,
    );
    let mut expected = [0; 4];
    legacy.argb8888(&raw, &mut expected, true);
    assert_eq!(&output[..], expected.map(u32::to_le_bytes).as_flattened());
}

#[stilra_unit::test]
fn hdr_shadow_at_604_nit_output_preserves_displayed_luminance() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let settings = Settings {
        white: Some(604),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    start_with_target(&mut state, settings, Pixels::Pending);
    let frame_transform = state
        .render
        .output_color
        .as_ref()
        .unwrap()
        .frame_transform();

    let source = pq_description();
    let raw = [pq_gray_word(100.), pq_gray_word(203.)];
    let mut image = Image::new(source);
    image.raw = PixelStorage::new(8);
    image
        .raw
        .copy_from_slice(raw.map(u32::to_le_bytes).as_flattened());

    let mut old_shadow = PixelStorage::new(8);
    mirror(
        &mut image,
        Shadow {
            pixels: &mut old_shadow,
            solid_rows: &mut [],
            stride: 2,
            ten_bit: false,
            alpha: false,
            white: 203.,
        },
        Rect::new(0, 0, 2, 1),
        None,
    );
    let mut fixed_shadow = PixelStorage::new(8);
    mirror(
        &mut image,
        Shadow {
            pixels: &mut fixed_shadow,
            solid_rows: &mut [],
            stride: 2,
            ten_bit: false,
            alpha: false,
            white: 604.,
        },
        Rect::new(0, 0, 2, 1),
        None,
    );

    let displayed_nits = |bytes: &[u8], pixel: usize| {
        let signal = f32::from(bytes[pixel * 4]) / 255.;
        let pq = frame_transform.pixel([signal; 3]);
        pq_decode(pq[1])
    };

    let old_100 = displayed_nits(&old_shadow, 0);
    let old_203 = displayed_nits(&old_shadow, 1);
    let new_100 = displayed_nits(&fixed_shadow, 0);
    let new_203 = displayed_nits(&fixed_shadow, 1);
    eprintln!(
        "604-nit HDR shadow displayed luminance: 100-nit PQ: {old_100:.1} -> {new_100:.1} nits; \
         203-nit PQ: {old_203:.1} -> {new_203:.1} nits"
    );

    // Old 203-nit shadow blew up by ~2-3x on a 604-nit output.
    assert!(
        old_100 > 250.,
        "expected old 100-nit shadow > 250 nits, got {old_100}"
    );
    assert!(
        old_203 > 400.,
        "expected old 203-nit shadow > 400 nits, got {old_203}"
    );

    // Fixed 604-nit shadow reproduces source luminance within 8-bit quantization.
    assert!(
        (new_100 - 100.).abs() <= 4.,
        "expected 100-nit shadow near 100 nits, got {new_100}"
    );
    assert!(
        (new_203 - 203.).abs() <= 6.,
        "expected 203-nit shadow near 203 nits, got {new_203}"
    );
}

#[stilra_unit::test]
fn shadow_white_changes_invalidate_cached_fallback_rows() {
    let source = pq_description();
    let raw = [pq_gray_word(203.)];
    let mut image = Image::new(source);
    image.raw = PixelStorage::new(4);
    image.raw.copy_from_slice(&raw[0].to_le_bytes());

    let mut at_203 = PixelStorage::new(4);
    mirror(
        &mut image,
        Shadow {
            pixels: &mut at_203,
            solid_rows: &mut [],
            stride: 1,
            ten_bit: false,
            alpha: false,
            white: 203.,
        },
        Rect::new(0, 0, 1, 1),
        None,
    );
    assert!(!image.shadow_mismatch(false, 203.));
    assert!(image.shadow_mismatch(false, 604.));

    let mut at_604 = PixelStorage::new(4);
    mirror(
        &mut image,
        Shadow {
            pixels: &mut at_604,
            solid_rows: &mut [],
            stride: 1,
            ten_bit: false,
            alpha: false,
            white: 604.,
        },
        Rect::new(0, 0, 1, 1),
        None,
    );
    assert!(!image.shadow_mismatch(false, 604.));
    assert!(image.shadow_mismatch(false, 203.));
    assert!(at_604[0] < at_203[0]);

    let mut back_203 = PixelStorage::new(4);
    mirror(
        &mut image,
        Shadow {
            pixels: &mut back_203,
            solid_rows: &mut [],
            stride: 1,
            ten_bit: false,
            alpha: false,
            white: 203.,
        },
        Rect::new(0, 0, 1, 1),
        None,
    );
    assert!(!image.shadow_mismatch(false, 203.));
    assert_eq!(&back_203[..], &at_203[..]);
}

#[stilra_unit::test]
fn mixed_hdr_shadow_white_follows_surface_output() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let default_white = ColorDescription::default().luminance.reference_white;
    assert_eq!(shadow_white(&state, &state.surfaces[1]), default_white);

    state.add_outputs(1);
    state.hdr.per_output = Some(true);
    state.outputs[0].hdr = true;
    state.outputs[0].canvas = Rect::new(0, 0, 1920, 1080);
    state.outputs[1].hdr = false;
    state.outputs[1].canvas = Rect::new(1920, 0, 1920, 1080);
    let hdr_id = state.outputs[0].id;
    let sdr_id = state.outputs[1].id;

    let settings = Settings {
        white: Some(604),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    start_with_target(&mut state, settings, Pixels::Pending);
    assert!(state.mixed_hdr());

    let surface = &mut state.surfaces[1];
    surface.image.w = 100;
    surface.image.h = 100;
    surface.decoration.border = false;

    // On HDR output -> 604 nits.
    surface.rect = Some(Rect::new(10, 10, 100, 100));
    surface.visual = None;
    assert_eq!(shadow_white(&state, &state.surfaces[1]), 604.);

    // On SDR output -> 203 nits.
    state.surfaces[1].rect = Some(Rect::new(2000, 10, 100, 100));
    assert_eq!(shadow_white(&state, &state.surfaces[1]), default_white);

    // Off-workspace capture falls back to `surface.output`.
    state.surfaces[1].rect = None;
    state.surfaces[1].output = Some(hdr_id);
    assert_eq!(shadow_white(&state, &state.surfaces[1]), 604.);
    state.surfaces[1].output = Some(sdr_id);
    assert_eq!(shadow_white(&state, &state.surfaces[1]), default_white);

    // Hostile non-positive / NaN white values clamp cleanly.
    assert_eq!(sdr_description(0.).luminance.reference_white, 1.);
    assert_eq!(sdr_description(-10.).luminance.reference_white, 1.);
    assert_eq!(
        sdr_description(f32::NAN).luminance.reference_white,
        default_white
    );
}
