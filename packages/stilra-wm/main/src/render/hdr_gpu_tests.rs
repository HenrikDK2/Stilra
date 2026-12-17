use super::*;

#[stilra_unit::test]
fn begin_keeps_converted_images_pixel_less_across_commits() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.ten_bit = true;
    surface.image_w = 8;
    surface.image_h = 8;
    surface.pixels = PixelStorage::new(8 * 8 * 4);
    let mut image = Image::new(ColorDescription::default());
    image.gpu = true;
    surface.hdr = Some(Box::new(image));
    let placeholder = surface.pixels.as_ptr();

    for _ in 0..2 {
        begin(surface);
        let image = surface.hdr.as_ref().unwrap();
        assert!(image.native().0.is_empty());
        assert_eq!(surface.pixels.len(), 8 * 8 * 4);
        assert_eq!(surface.pixels.as_ptr(), placeholder);
    }
}
