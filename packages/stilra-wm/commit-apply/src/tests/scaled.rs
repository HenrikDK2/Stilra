use wm_commit::viewport::Swapped;
use wm_commit_pixels::scaled::ScaledStateOps as _;
use wm_commit_pixels::scaled::crop::ScaledCropSurfaceOps as _;
use wm_commit_pixels::scaled::gpu::ScaledGpuSurfaceOps as _;
use wm_commit_pixels::scaled::rescale::ScaledRescaleStateOps as _;
use wm_core::pixels::PixelStorage;
use wm_core_api::layout::Rect;
use wm_output::scale::resample::{Source, resample};

#[test]
fn viewport_changes_repaint_every_pixel_of_a_reused_image() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.drag.role = true;
    surface.scale = wm_output::scale::Scale::ONE;
    surface.image.w = 64;
    surface.image.h = 64;
    surface.image.pixels = PixelStorage::new(64 * 64 * 4);
    for (i, byte) in surface.image.pixels.iter_mut().enumerate() {
        *byte = (i ^ (i >> 8)) as u8;
    }
    let original = surface.image.pixels.to_vec();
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
        assert_eq!(&surface.image.pixels[..], &expected);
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

#[test]
fn row_crop_reuses_full_buffer_and_reveals_hidden_rows() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.drag.role = true;
    surface.scale = wm_output::scale::Scale::ONE;
    surface.image.w = 16;
    surface.image.h = 32;
    surface.image.pixels = PixelStorage::new(64 * 32);
    for (i, byte) in surface.image.pixels.iter_mut().enumerate() {
        *byte = (i ^ (i >> 8)) as u8;
    }
    let mut original = surface.image.pixels.to_vec();
    let base = surface.image.pixels.as_ptr();
    surface.scaling.current.source = Some([0., 4., 16., 16.]);
    surface.scaling.pending = surface.scaling.current;
    state.show_buffer_image(1);
    let surface = &mut state.surfaces[1];
    assert_eq!(surface.image.pixels.as_ptr(), base.wrapping_add(256));
    assert_eq!(surface.image.pixels.pin().unwrap().1, 256);
    assert_eq!(surface.image.pixels.lend().bytes(), &original[256..1280]);
    assert!(surface.scaling.other.as_ref().unwrap().pixels.is_empty());

    // Simulate a partial buffer update with unchanged placement.
    surface.restore_row_crop();
    let mut parked = surface.scaling.other.take().unwrap();
    parked.swap_image(&mut surface.image);
    surface.scaling.other = Some(parked);
    surface.image.pixels[640] = 77;
    original[640] = 77;
    surface.damage.add(Rect::new(0, 10, 1, 1));
    surface.scaling.resample = true;
    state.finish_scaled_import(1);
    let surface = &mut state.surfaces[1];
    assert_eq!(&surface.image.pixels[..], &original[256..1280]);
    assert_eq!(
        surface.damage.iter().collect::<Vec<_>>(),
        [Rect::new(0, 5, 3, 4)]
    );

    for (top, height) in [(16, 16), (0, 24)] {
        let surface = &mut state.surfaces[1];
        surface.scaling.pending.source = Some([0., top as f64, 16., height as f64]);
        surface.damage.clear();
        assert!(state.begin_scaled_import(1));
        state.finish_scaled_import(1);
        let surface = &state.surfaces[1];
        assert_eq!(
            &surface.image.pixels[..],
            &original[top * 64..(top + height) * 64]
        );
        assert_eq!(surface.image.pixels.as_ptr(), base.wrapping_add(top * 64));
        assert_eq!(
            surface.damage.iter().collect::<Vec<_>>(),
            [Rect::new(0, 0, 16, height as i32)]
        );
    }

    // A color conversion needs an independent physical image.
    let surface = &mut state.surfaces[1];
    surface.materialize_scaled_pixels();
    assert_eq!(&surface.image.pixels[..], &original[..24 * 64]);
    surface.image.pixels.fill(0);
    surface.scaling.pending.source = Some([2., 4., 8., 8.]);
    assert!(state.begin_scaled_import(1));
    state.finish_scaled_import(1);
    let surface = &mut state.surfaces[1];
    for (y, row) in surface.image.pixels.as_chunks::<32>().0.iter().enumerate() {
        let start = (y + 4) * 64 + 8;
        assert_eq!(row, &original[start..start + 32]);
    }
    surface.scaling.pending.source = None;
    assert!(state.begin_scaled_import(1));
    state.finish_scaled_import(1);
    assert_eq!(&state.surfaces[1].image.pixels[..], &original);
}

#[test]
fn native_color_images_keep_the_buffer_image_for_importers() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.drag.role = true;
    surface.mapped = true;
    surface.image.ten_bit = true;
    surface.scale = wm_output::scale::Scale::ONE;
    surface.image.w = 64;
    surface.image.h = 64;
    surface.image.pixels = PixelStorage::new(64 * 64 * 4);
    for (i, byte) in surface.image.pixels.iter_mut().enumerate() {
        *byte = (i ^ (i >> 8)) as u8;
    }
    let original = surface.image.pixels.to_vec();
    surface.scaling.current.destination = Some((32, 32));
    state.show_buffer_image(1);
    wm_commit_pixels::hdr_import::import(&mut state, 1);

    for (width, height, left) in [(32, 32, 8), (16, 32, 0), (40, 24, 16)] {
        let surface = &mut state.surfaces[1];
        surface.scaling.pending.destination = Some((width, height));
        surface.scaling.pending.source = Some([f64::from(left), 0., 48., 64.]);
        surface.damage.clear();
        assert!(state.begin_scaled_import(1));
        wm_commit_pixels::hdr_import::begin(&mut state.surfaces[1]);
        let surface = &state.surfaces[1];
        assert_eq!((surface.image.w, surface.image.h), (64, 64));
        assert_eq!(&surface.image.pixels[..], &original);

        state.finish_scaled_import(1);
        wm_commit_pixels::hdr_import::import(&mut state, 1);
        let surface = &state.surfaces[1];
        let mut expected = vec![0; (width * height * 4) as usize];
        resample(
            &Source {
                pixels: &original,
                width: 64,
                height: 64,
                ten_bit: true,
            },
            &surface.scaling.placement.unwrap(),
            &mut expected,
            (0, 0, width, height),
        );
        assert_eq!(
            surface.image.hdr.as_ref().unwrap().native().0,
            &expected[..]
        );
    }
}
