//! Exercise the real edge shaders on devices without dma-buf import. An ordinary
//! texture supplies the sampled channels a video conversion would return.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::prelude::*;
use crate::vk::{Area, Canvas, Device, QuadPipelines};
use std::ptr::null;
use std::rc::Rc;
use stilra_sys_vulkan_effects::quad::*;
use stilra_sys_vulkan_pipelines::shaders;

fn use_bottom_shader(graphics: &mut QuadPipelines) {
    // SAFETY: checked-in SPIR-V with the quad layout, all of this device.
    let (vertex, fragment, pipeline) = unsafe {
        let vertex = graphics.module(shaders::QUAD).unwrap();
        let fragment = graphics.module(shaders::BOTTOM).unwrap();
        let pipeline = graphics
            .pipeline_with(vertex, fragment, graphics.layout())
            .unwrap();
        (vertex, fragment, pipeline)
    };

    // SAFETY: the pipeline was just built for this device and layout, and moves to `graphics`.
    let old = unsafe { graphics.replace_pipeline(BLIT_PIPELINE, pipeline) };
    let device = graphics.device().device();

    // SAFETY: this new graphics object has no recorded work. The modules were
    // consumed synchronously, and only the replaced pipeline is no longer owned.
    unsafe {
        (graphics.functions().destroy_shader)(device, vertex, null());
        (graphics.functions().destroy_shader)(device, fragment, null());
        (graphics.functions().destroy_pipeline)(device, old, null());
    }
}

fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

fn check_edges(video: bool, crop: [i32; 4]) {
    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };

    eprintln!("Vulkan: {} ({})", device.name(), device.driver());
    let mut graphics = QuadPipelines::new(Rc::new(device)).unwrap();
    if video {
        use_bottom_shader(&mut graphics);
    }

    // SAFETY: the canvas is private to this function or test.
    let mut canvas = unsafe { Canvas::new(Rc::new(graphics), 24, 16) }.unwrap();
    let mut uploads = canvas.uploads().unwrap();
    let pixels: Vec<_> = (0..16 * 12)
        .flat_map(|i| [0, (i % 16 * 7 + i / 16 * 9) as u8, 0, 255])
        .collect();
    if video {
        uploads.linear_texture(1, 16, 12, true).unwrap();
    } else {
        uploads.texture(1, 16, 12, true).unwrap();
    }

    uploads.write(1, area(0, 0, 16, 12), &pixels, &[]).unwrap();
    let mut paint = uploads.paint().unwrap();
    let image = area(4, 4, 16, 8);
    let edge = Texture::Edge(1, [4., 4., 16., 8.]);
    let mut quad = paint.resolve_quad(edge, false, 1.).unwrap();
    quad.crop = crop;
    if video {
        quad.ycbcr_bottom = Some([0.2126, 0.0722]);
        quad.height = 12;
    }

    let strips = [
        area(0, 0, 24, 4),
        area(0, 12, 24, 4),
        area(0, 4, 4, 8),
        area(20, 4, 4, 8),
    ];
    for strip in strips {
        paint.set_area(strip, strip).unwrap();
        paint.record_quad(&quad, None, 1.);
    }

    // Follow the strips with an ordinary draw so a stale edge push also fails.
    quad.edge_image = [0.; 4];
    paint.set_area(image, image).unwrap();
    paint.record_quad(&quad, None, 1.);
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    let data = canvas.dump().unwrap();
    let pixels = data.as_chunks::<4>().0;
    assert_ne!(pixels[4 * 24 + 4], pixels[11 * 24 + 19]);
    for y in 0_usize..16 {
        for x in 0_usize..24 {
            assert_eq!(
                pixels[y * 24 + x],
                pixels[y.clamp(4, 11) * 24 + x.clamp(4, 19)],
                "video={video}, crop={crop:?}, ({x},{y})"
            );
        }
    }
}

#[test]
fn cropped_nearest_sampling_repeats_the_interpolated_edge() {
    check_edges(false, [3, 2, 9, 7]);
}

#[test]
fn bottom_sited_video_repeats_the_placed_image_edges() {
    check_edges(true, [0; 4]);
    check_edges(true, [3, 2, 9, 7]);
}
