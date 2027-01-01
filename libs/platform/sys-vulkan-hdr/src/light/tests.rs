#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::shaders::Color;
use crate::vk::{Canvas, QuadPipelines};
use crate::vk::{Device, test_hooks};
use std::rc::Rc;
use stilra_sys_vulkan_frame::output_stage::LIGHT_IDLE_FRAMES;
use stilra_sys_vulkan_pipelines::hdr_pipelines::OutputPipeline;

fn full(width: u32, height: u32) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

fn color() -> Color {
    let weights = [0.2627, 0.678, 0.0593];
    Color {
        rows: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        src: [203., 10000., 1., 0.],
        dst: [203., 1000., 1., 0.],
        src_y: weights,
        src_tf: 1 | shaders::OPAQUE,
        dst_y: weights,
        dst_tf: 1,
        tone: [0.; 4],
    }
}

fn open_canvas(width: u32, height: u32) -> Option<Canvas> {
    open_with(width, height, QuadPipelines::new)
}

fn open_with(
    width: u32,
    height: u32,
    pipelines: impl FnOnce(Rc<Device>) -> Result<QuadPipelines>,
) -> Option<Canvas> {
    let mut device = Device::open(0).ok()?;
    test_hooks::hook_device(&mut device);
    let mut graphics = pipelines(Rc::new(device)).unwrap();
    test_hooks::hook_pipelines(&mut graphics);
    let graphics = Rc::new(graphics);
    // SAFETY: the canvas is private to this function or test.
    Some(unsafe { Canvas::new(graphics, width, height) }.unwrap())
}

fn run_hdr_frame(canvas: &mut Canvas, direct: bool) {
    let area = full(canvas.extent.width, canvas.extent.height);
    let params = color();
    let uploads = canvas.uploads().unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(area, [0.3, 0.5, 0.7, 1.0]).unwrap();
    let mut light = if direct {
        paint.light_encoded().unwrap()
    } else {
        paint.light().unwrap()
    };
    light.frame(area, &params).unwrap();
    let fence = light
        .submit([area], None, (&params, &[]), std::iter::empty())
        .unwrap();
    canvas.reap_completed().unwrap();
    drop(fence);
}

#[test]
fn cached_target_view_sets_skip_descriptor_updates_when_rotating() {
    let Some(mut canvas) = open_canvas(32, 24) else {
        return eprintln!("skipped: no Vulkan device");
    };

    canvas.ensure_target().unwrap();
    let graphics = canvas.graphics.clone();
    let second = stilra_sys_vulkan_resources::target::OutputTarget::new(graphics, 32, 24).unwrap();
    canvas.chain = vec![None, Some(second)];

    // First pass over each target allocates and updates its cached descriptor set.
    canvas.select(0);
    run_hdr_frame(&mut canvas, true);
    canvas.select(1);
    run_hdr_frame(&mut canvas, true);

    assert_eq!(canvas.hdr.as_ref().unwrap().frame_sets.len(), 2);

    // Subsequent rotations between the two views perform zero vkUpdateDescriptorSets.
    assert!(test_hooks::take().descriptor_updates > 0, "the hook counts");
    for index in [0, 1, 0, 1] {
        canvas.select(index);
        run_hdr_frame(&mut canvas, true);
    }

    let stats = test_hooks::take();
    assert_eq!(stats.descriptor_updates, 0);

    // Dropping a non-current cached target removes its descriptor set cleanly.
    canvas.select(0);
    // A submitted frame may still use the image: shrinking waits for it.
    drop(canvas.uploads().unwrap().paint().unwrap().submit().unwrap());
    assert!(!canvas.slot.confirmed());
    assert!(canvas.shrink_scanout(1));
    assert!(canvas.slot.confirmed());
    assert_eq!(canvas.hdr.as_ref().unwrap().frame_sets.len(), 1);
}

/// Neither path may compile inside the frame that first switches to it.
#[test]
fn a_pq_output_prepares_the_path_it_has_not_used_between_frames() {
    use OutputPipeline::{ColorPq, Encode};

    for direct in [true, false] {
        let Some(mut canvas) = open_canvas(32, 24) else {
            return eprintln!("skipped: no Vulkan device");
        };
        let (used, other) = if direct {
            (ColorPq, Encode)
        } else {
            (Encode, ColorPq)
        };

        run_hdr_frame(&mut canvas, direct);
        let graphics = canvas.graphics.clone();
        assert!(graphics.has_built(used));
        assert!(!graphics.has_built(other), "one pipeline per frame");

        for _ in 0..3 {
            run_hdr_frame(&mut canvas, direct);
        }
        assert!(graphics.has_built(other));
    }
}

#[test]
fn an_sdr_output_never_builds_the_pq_paths() {
    let Some(canvas) = open_canvas(32, 24) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let graphics = &canvas.graphics;

    for _ in 0..8 {
        graphics.prebuild_step();
    }
    assert!(graphics.has_built(OutputPipeline::Shadow));
    assert!(!graphics.has_built(OutputPipeline::ColorPq));
    assert!(!graphics.has_built(OutputPipeline::Encode));
}

#[test]
fn idle_light_image_evicts_after_direct_frames_and_reallocates_cleanly() {
    let (width, height) = (32, 24);
    let Some(mut canvas) = open_canvas(width, height) else {
        return eprintln!("skipped: no Vulkan device");
    };

    run_hdr_frame(&mut canvas, false);
    let expected = canvas.dump_codes().unwrap().expect("PQ codes");
    let light_bytes = width as usize * height as usize * 8;
    let with_light = canvas.hdr.as_ref().unwrap().image_bytes();
    assert!(canvas.hdr.as_ref().unwrap().light.is_some());
    assert!(canvas.hdr.as_ref().unwrap().lit);

    // One frame shy of the idle threshold retains the light image.
    for _ in 0..LIGHT_IDLE_FRAMES - 1 {
        run_hdr_frame(&mut canvas, true);
    }
    assert!(canvas.hdr.as_ref().unwrap().light.is_some());

    // A Paint::light() frame resets the idle counter.
    run_hdr_frame(&mut canvas, false);
    assert_eq!(canvas.hdr.as_ref().unwrap().idle_light_frames, 0);

    // LIGHT_IDLE_FRAMES consecutive direct-encode frames evict stage.light on completion.
    for _ in 0..LIGHT_IDLE_FRAMES {
        run_hdr_frame(&mut canvas, true);
    }
    let stage = canvas.hdr.as_ref().unwrap();
    assert!(stage.light.is_none());
    assert!(!stage.lit);
    assert_eq!(stage.image_bytes(), with_light - light_bytes);

    // Next Paint::light() reallocates cleanly with Stage::Discard and matches bit-for-bit.
    run_hdr_frame(&mut canvas, false);
    assert!(canvas.hdr.as_ref().unwrap().light.is_some());
    assert!(canvas.hdr.as_ref().unwrap().lit);
    let after = canvas.dump_codes().unwrap().expect("PQ codes");
    assert_eq!(after, expected);
}

#[test]
fn consecutive_same_pipeline_quads_skip_redundant_binds() {
    let Some(mut canvas) = open_canvas(32, 24) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let area = Area {
        x: 0,
        y: 0,
        width: 8,
        height: 8,
    };

    // Warm up and upload one opaque texture.
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(1, 8, 8, false).unwrap();
    uploads.write(1, area, &[128u8; 8 * 8 * 4], &[]).unwrap();
    let fence = uploads.paint().unwrap().submit().unwrap();
    canvas.reap_completed().unwrap();
    drop(fence);

    // Three opaque fills + three identical blits should bind only 2 pipelines total.
    test_hooks::take();
    let uploads = canvas.uploads().unwrap();
    let mut paint = uploads.paint().unwrap();
    for x in [0, 8, 16] {
        paint
            .fill(Area { x, ..area }, [0.2, 0.3, 0.4, 1.0])
            .unwrap();
    }
    for x in [0, 8, 16] {
        let target = Area { x, ..area };
        paint.blit(1, target, target, 1.0).unwrap();
    }
    let fence = paint.submit().unwrap();
    canvas.reap_completed().unwrap();
    drop(fence);

    let stats = test_hooks::take();
    assert_eq!(stats.draws, 6);
    assert_eq!(stats.pipeline_binds, 2);
}

mod recovery;
