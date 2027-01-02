//! Isolated process proving a warm SDR shadow repaint allocates nothing.

use stilra_color::{ColorDescription, Transfer};
use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_commit_model::hdr_image::Image;
use wm_core_api::{layout::Rect, pixels::PixelStorage};
use wm_scene::{
    mirror::{Shadow, mirror},
    pixels::hdr_content,
};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_shadow_repaint_does_not_allocate() {
    let source = ColorDescription {
        transfer: Transfer::Pq,
        ..ColorDescription::scrgb()
    };
    let mut image = Image::new(source);
    image.raw = PixelStorage::new(16 * 16 * 4);
    let mut output = PixelStorage::new(16 * 16 * 4);
    let mut solid_rows = [None; 16];
    let white = ColorDescription::default().luminance.reference_white;
    let mut frame = || {
        assert!(hdr_content(&image.source));
        let shadow = Shadow {
            pixels: &mut output,
            solid_rows: &mut solid_rows,
            stride: 16,
            ten_bit: false,
            alpha: true,
            white,
        };
        mirror(&mut image, shadow, Rect::new(0, 0, 16, 16), None);
    };

    // The first frame builds the conversion tables.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
