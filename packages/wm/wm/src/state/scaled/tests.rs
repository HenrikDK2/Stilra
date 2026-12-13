use super::*;

#[test]
fn viewport_changes_repaint_every_pixel_of_a_reused_image() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.drag_icon = true;
    surface.scale = crate::scale::Scale::ONE;
    surface.image_w = 64;
    surface.image_h = 64;
    surface.pixels = PixelStorage::new(64 * 64 * 4);
    for (i, byte) in surface.pixels.iter_mut().enumerate() {
        *byte = (i ^ (i >> 8)) as u8;
    }
    let original = surface.pixels.to_vec();
    surface.scaling.current.destination = Some((32, 16));
    state.show_buffer_image(1);

    for (width, height, left) in [(16, 32, 0), (16, 32, 16), (12, 8, 8), (40, 32, 0)] {
        let surface = &mut state.surfaces[1];
        surface.scaling.pending.destination = Some((width, height));
        surface.scaling.pending.source = Some([f64::from(left), 0., 48., 64.]);
        surface.damage.clear();
        assert!(state.begin_scaled_import(1));
        state.finish_scaled_import(1);
        let surface = &state.surfaces[1];
        let mut expected = vec![0; (width * height * 4) as usize];
        resample(
            &Source {
                pixels: &original,
                width: 64,
                height: 64,
                ten_bit: false,
            },
            &surface.scaling.placement.unwrap(),
            &mut expected,
            (0, 0, width, height),
        );
        assert_eq!(&surface.pixels[..], &expected);
        assert_eq!(
            &surface.scaling.other.as_ref().unwrap().pixels[..],
            &original
        );
    }
}

#[test]
fn only_unchanged_scaled_targets_preserve_damage() {
    let (mut image, full) = Swapped::target(None, 128, 64);
    assert!(full);
    image.pixels.fill(7);
    let original = image.pixels.as_ptr();
    let (image, full) = Swapped::target(Some(image), 128, 64);
    assert!(!full);
    assert_eq!(image.pixels[0], 7);
    let (image, full) = Swapped::target(Some(image), 64, 128);
    assert!(full);
    assert_eq!(image.pixels.as_ptr(), original);
    let (image, full) = Swapped::target(Some(image), 64, 32);
    assert!(full);
    assert_eq!(image.pixels.len(), 64 * 32 * 4);
    let pin = image.pixels.pin().unwrap().0;
    let (image, full) = Swapped::target(Some(image), 256, 96);
    assert!(full);
    assert_eq!(image.pixels.len(), 256 * 96 * 4);
    assert_ne!(image.pixels.as_ptr() as usize, pin.address());
}
