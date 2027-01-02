pub(crate) mod outputs;

use super::*;
use stilra_color::{Luminance, Primaries, Transfer, pq_decode, pq_encode};
use wm_color_ops::output_color::{Settings, start_with_target};
use wm_commit_model::hdr_image::Image;
use wm_core::pixels::PixelStorage;
use wm_core::{layout::Rect, pixels::Pixels};
use wm_scene::mirror::{Shadow, mirror};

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
fn hdr_shadow_at_604_nit_output_preserves_displayed_luminance() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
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
