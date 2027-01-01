use super::{Shadow, mirror};
use stilra_color::{
    ColorDescription, Luminance, Options, Primaries, Transfer, Transform, pq_encode,
};
use wm_commit_model::hdr_image::Image;
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;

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

#[test]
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

#[test]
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
