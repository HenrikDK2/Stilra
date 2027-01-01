//! A fullscreen transition can change the matte without a new client buffer.
use super::*;
use crate::commit::lazy::renderer::GpuLazyRenderer;
use crate::render::gpu::compose::GpuCompose;
use crate::{render::gpu::Renderer, state::access::AccessState as _};

fn prepare(state: &mut State, native: bool, patch: bool) {
    state.w = WIDTH;
    state.h = HEIGHT;
    state.dirty = crate::render::Damage::new(WIDTH, HEIGHT);
    let bounds = state.bounds();
    let surface = &mut state.surfaces[1];
    image(surface, native);
    surface.image.alpha = true;
    surface.decoration.border = false;
    surface.rect = Some(bounds);
    let pixels = if native {
        &mut surface.scaling.other.as_mut().unwrap().pixels
    } else {
        &mut surface.image.pixels
    };
    for pixel in pixels.as_chunks_mut::<4>().0 {
        *pixel = [21, 64, 101, 128];
    }
    if patch {
        pixels[..8].copy_from_slice(&PATCH);
    }
}

const WIDTH: i32 = 8;
const HEIGHT: i32 = 4;
const PATCH: [u8; 8] = [100, 91, 82, 124, 26, 34, 64, 77];

fn renderer(graphics: &Rc<QuadPipelines>) -> Renderer {
    Renderer::new(wm_gpu::Renderer::new(
        Canvas::new(graphics.clone(), WIDTH as u32, HEIGHT as u32).unwrap(),
    ))
}

fn draw(gpu: &mut Renderer, state: &mut State, fullscreen: bool, opacity: u8) -> Vec<u8> {
    state.render.effects_enabled = fullscreen || opacity != 100;
    state.surfaces[1].material.force_opaque = fullscreen;
    state.surfaces[1].material.effects.opacity = opacity;
    state.dirty.add(state.bounds());
    drop(gpu.draw(state).unwrap());
    gpu.core.canvas.completed().unwrap();
    gpu.core.canvas.dump().unwrap()
}

#[stilra_unit::test]
fn fullscreen_keeps_texture_only_pixels_across_matte_changes() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    for native in [false, true] {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        prepare(&mut state, native, false);
        let mut gpu = renderer(&graphics);
        // An initially opaque view keeps CPU pixels. Exiting fullscreen
        // uploads the alpha channel before the texture can be the only copy.
        let mut previous = draw(&mut gpu, &mut state, true, 100);
        let id = state.surfaces[1].id;
        assert!(!state.surfaces[1].image.upload.lazy);
        for (fullscreen, opacity, patched) in [
            (false, 85, false),
            (true, 100, false),
            (true, 100, true),
            (false, 100, true),
            (false, 60, true),
        ] {
            if fullscreen && patched {
                gpu.commit_rows(id, Rect::new(0, 0, 2, 1))
                    .unwrap()
                    .copy_from_slice(&PATCH);
            }
            let actual = draw(&mut gpu, &mut state, fullscreen, opacity);
            let (_display, mut fresh, _client) = crate::backend::kms::cursor_state();
            prepare(&mut fresh, native, patched);
            let expected = draw(&mut renderer(&graphics), &mut fresh, fullscreen, opacity);
            assert!(previous != expected);
            assert!(
                actual == expected,
                "native={native}, fullscreen={fullscreen}, opacity={opacity}, patched={patched}"
            );
            assert!(state.surfaces[1].image.upload.lazy);
            // A driver may recycle bytes from an uninitialized replacement.
            // Check that the retained image still takes ARGB commits too.
            assert!(gpu.takes_commits(&state.surfaces[1]));
            previous = actual;
        }
    }
}
