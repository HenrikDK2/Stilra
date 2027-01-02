use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_window_ops::overview::OverviewControlState as _;
pub(crate) mod fullscreen;
pub(crate) mod park;

use std::rc::Rc;
use stilra_sys_vulkan::vk::Canvas;
use stilra_sys_vulkan::vk::{Area, Device, QuadPipelines};
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::shm::Buffer;
use wm_commit::viewport::Swapped;
use wm_commit_pixels::scaled::downscale::ScaledDownscaleStateOps as _;
use wm_commit_pixels::scaled::texture::ScaledTextureSurfaceOps as _;
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;
use wm_gpu_scene::retention::*;
use wm_gpu_scene::{cursor, overview};
use wm_state::{State, Surface};

fn pixels() -> PixelStorage {
    let mut pixels = PixelStorage::new(8 * 4 * 4);
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel.copy_from_slice(&[index as u8 * 3, 37, 91, 255]);
    }
    pixels
}

fn image(surface: &mut Surface, native: bool) {
    surface.mapped = true;
    surface.rect = None;
    surface.image.w = 8;
    surface.image.h = 4;
    surface.image.pixels = pixels();
    if native {
        surface.scaling.other = Some(Box::new(Swapped {
            width: 8,
            height: 4,
            pixels: std::mem::take(&mut surface.image.pixels),
        }));
        surface.scaling.gpu_pixels = Some(Default::default());
        (surface.image.w, surface.image.h) = (4, 2);
    }
}

#[stilra_unit::test]
fn hidden_textures_require_complete_current_cpu_pixels_before_eviction() {
    for native in [false, true] {
        let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
        image(&mut state.surfaces[1], native);
        assert!(!keep_texture(&state, &state.surfaces[1]));

        state.surfaces[1].image.upload.lazy = true;
        assert!(keep_texture(&state, &state.surfaces[1]));
        state.surfaces[1].image.upload.lazy = false;
        state.surfaces[1].image.upload.lost = true;
        assert!(keep_texture(&state, &state.surfaces[1]));
        state.surfaces[1].image.upload.lost = false;

        if native {
            state.surfaces[1].scaling.other.as_mut().unwrap().pixels = PixelStorage::new(4);
        } else {
            state.surfaces[1].image.pixels = PixelStorage::new(4);
        }
        assert!(keep_texture(&state, &state.surfaces[1]));
    }
}

#[stilra_unit::test]
fn visible_capture_and_sampled_dma_images_are_not_evicted() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    image(&mut state.surfaces[1], false);
    state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
    assert!(keep_texture(&state, &state.surfaces[1]));
    state.surfaces[1].rect = None;
    state.surfaces[1].captured = true;
    assert!(keep_texture(&state, &state.surfaces[1]));
    state.surfaces[1].captured = false;

    // Sampled dma-bufs keep a fully sized placeholder that is not current CPU pixels.
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = client
        .create_resource::<WlBuffer, _, State>(
            &display.handle(),
            1,
            Buffer::test_shm(&client, 8, 4),
        )
        .unwrap();
    state.surfaces[1].dma.current = Some(buffer);
    assert!(keep_texture(&state, &state.surfaces[1]));
}

#[stilra_unit::test]
fn hidden_cpu_and_native_images_reveal_with_exact_pixels_after_eviction() {
    let device = match Device::open(0) {
        Ok(device) => device,
        Err(error) => {
            eprintln!("skipped: Vulkan retention pixels unavailable: {error}");
            return;
        }
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, 8, 4).unwrap();
    let area = Area {
        x: 0,
        y: 0,
        width: 8,
        height: 4,
    };
    let holds = wm_gpu_frame::shm_holds::Holds::default();
    let mut retention = Retention::default();

    for native in [false, true] {
        let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
        image(&mut state.surfaces[1], native);
        let surface = &state.surfaces[1];
        let id = surface.id;
        let source = surface
            .native_scaled_image()
            .map_or(&surface.image.pixels, |image| &image.pixels);
        let expected = source.to_vec();
        let upload = |canvas: &mut Canvas| {
            let mut uploads = canvas.uploads().unwrap();
            if native {
                assert!(uploads.linear_texture(id, 8, 4, false).unwrap());
            } else {
                assert!(uploads.texture(id, 8, 4, false).unwrap());
            }
            uploads.write(id, area, &expected, &[]).unwrap();
            drop(uploads.paint().unwrap().submit().unwrap());
            canvas.reap_completed().unwrap();
        };
        upload(&mut canvas);
        let bytes = canvas
            .texture_memory()
            .find(|texture| texture.id == id)
            .unwrap()
            .bytes;
        assert!(bytes >= expected.len());
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(false));
        let mut uploads = canvas.uploads().unwrap();
        uploads.retain(|id| retention.texture(id) == Some(true));
        drop(uploads.paint().unwrap().submit().unwrap());
        canvas.reap_completed().unwrap();
        assert_eq!(canvas.texture_counts(), (0, 0));
        state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(true));
        upload(&mut canvas);
        assert_eq!(
            &canvas.read_texture_pixels(id, expected.len()).unwrap()[..],
            expected
        );
        canvas.reap_completed().unwrap();
        canvas.discard_texture(id);
        eprintln!("finding: hidden native={native} released {bytes} texture bytes; reveal exact");
    }
}

#[stilra_unit::test]
fn frame_resources_follow_overview_and_cursor_without_becoming_mapped() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let id = state.surfaces[1].id;
    let retention = Retention {
        mapped: vec![(id, true)],
        ..Default::default()
    };
    state.pointer.cursor.pass = None;
    assert!(!retention.for_frame(&state)(cursor::TEXTURE));
    assert!(!retention.for_frame(&state)(overview::CHROME_TEXTURE));
    state.pointer.cursor.pass = Some(Rect::new(0, 0, 20, 20));
    state.model.insert_with_geometry(id, None, None);
    state.cycle_overview();
    let keep = retention.for_frame(&state);
    assert!(keep(cursor::TEXTURE));
    assert!(keep(overview::CHROME_TEXTURE));
    assert!(keep(id));
    assert!(!keep(wm_compose::gpu_ghost::ghost_texture(id)));
    assert_eq!(retention.texture(overview::CHROME_TEXTURE), None);
}
