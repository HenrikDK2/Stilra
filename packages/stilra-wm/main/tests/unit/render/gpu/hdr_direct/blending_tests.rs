use stilra_sys_vulkan::shaders::Color;
use wm_core::layout::Rect;
use wm_gpu_frame::hdr_direct::*;

fn layer(id: u32, opaque: bool, content: Rect) -> HdrLayer {
    HdrLayer {
        texture: id,
        opaque,
        above: Rect::default(),
        buffer: content,
        content,
        transform: Color {
            rows: [[0.; 4]; 3],
            src: [0.; 4],
            dst: [0.; 4],
            src_y: [0.; 3],
            src_tf: 0,
            dst_y: [0.; 3],
            dst_tf: 0,
            tone: [0.; 4],
        },
    }
}

#[stilra_unit::test]
fn covered_and_encodes_directly_use_prebuilt_hdr_layers() {
    let full = Rect::new(0, 0, 100, 100);
    let half = Rect::new(0, 0, 50, 100);
    let opaque = layer(1, true, full);
    let translucent = layer(2, false, half);

    assert!(covered(std::slice::from_ref(&opaque), half));
    assert!(!covered(std::slice::from_ref(&translucent), half));
    assert!(encodes_directly(&[opaque], &[half], &[], false));
    assert!(!encodes_directly(&[translucent], &[half], &[], false));
}

#[stilra_unit::test]
fn sdr_foreground_requires_light_only_for_its_damage() {
    let mut image = layer(1, true, Rect::new(0, 0, 100, 100));
    image.above = Rect::new(10, 10, 20, 20);
    let layers = &[image];
    assert!(encodes_directly(
        layers,
        &[Rect::new(30, 10, 1, 1)],
        &[],
        false
    ));
    assert!(!encodes_directly(
        layers,
        &[Rect::new(29, 10, 1, 1)],
        &[],
        false
    ));
}
