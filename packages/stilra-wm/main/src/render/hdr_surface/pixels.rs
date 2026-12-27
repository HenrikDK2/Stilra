//! Row conversion from native HDR pixels to the SDR shadow.
use stilra_color::{ColorDescription, Options, Rows, Transform};

pub(super) fn sdr_rows(source: &ColorDescription, ten_bit: bool) -> Rows {
    let transfer =
        Transform::from_surface(source, &ColorDescription::default(), Options::default());
    if ten_bit {
        transfer.rows10()
    } else {
        transfer.rows()
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn sdr_mirror_matches_the_conversion_with_pq_kernels_attached() {
    use crate::{
        render::hdr_surface::{
            Image,
            mirror::{Shadow, mirror},
        },
        state::PixelStorage,
    };
    use stilra_color::Transfer;
    use wm_core::layout::Rect;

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
