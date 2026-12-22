//! Downscales that no commit asks for.

use super::*;
use crate::{
    handlers::viewporter::Swapped,
    scale::surface::Placement,
    state::{Downscale as Choice, PixelStorage},
};
use std::{collections::HashSet, rc::Rc};
use stilra_sys_vulkan::vk::{Canvas, Device, QuadPipelines};

const BUFFER: (i32, i32) = (2048, 1536);
const SHOWN: (i32, i32) = (1024, 768);
const QUIET_NS: u64 = 10_000_000_000;

/// One window over the whole screen that draws noise at twice the size it shows.
struct Scene {
    gpu: Renderer,
    state: State,
    /// Keeps the display and the client alive.
    _client: Box<dyn std::any::Any>,
}

impl Scene {
    fn new(graphics: &Rc<QuadPipelines>) -> Self {
        let canvas = Canvas::new(graphics.clone(), SHOWN.0 as u32, SHOWN.1 as u32).unwrap();
        let (display, mut state, client) = crate::backend::kms::cursor_state();
        (state.w, state.h) = SHOWN;
        state.dirty = crate::render::Damage::new(SHOWN.0, SHOWN.1);
        let screen = state.bounds();
        let surface = &mut state.surfaces[1];
        let mut pixels = PixelStorage::new((BUFFER.0 * BUFFER.1 * 4) as usize);
        let mut noise = 0x9e37_79b9_u32;
        for pixel in pixels.as_chunks_mut::<4>().0 {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            *pixel = noise.to_le_bytes();
        }
        surface.mapped = true;
        surface.alpha = false;
        surface.visual = None;
        surface.rect = Some(screen);
        (surface.image_w, surface.image_h) = SHOWN;
        surface.scaling.gpu_pixels = Some(Default::default());
        surface.scaling.other = Some(Box::new(Swapped {
            width: BUFFER.0,
            height: BUFFER.1,
            pixels,
        }));
        surface.scaling.current.buffer_scale = 2;
        surface.scaling.pending = surface.scaling.current;
        surface.scaling.placement = Some(Placement {
            subpixels: [0; 4],
            crop: (0, 0, BUFFER.0, BUFFER.1),
            logical: SHOWN,
            physical: SHOWN,
            transform: Default::default(),
        });

        Self {
            gpu: Renderer::new(wm_gpu::Renderer::new(canvas)),
            state,
            _client: Box::new((display, client)),
        }
    }

    fn window(&mut self) -> &mut Surface {
        &mut self.state.surfaces[1]
    }

    /// Draws the screen; whether only the small texture is left, and what the screen shows.
    fn draw(&mut self) -> (bool, Vec<u8>) {
        let id = self.window().id;
        self.state.dirty.add(self.state.bounds());
        drop(self.gpu.draw(&mut self.state).unwrap());
        let canvas = &mut self.gpu.core.canvas;
        canvas.completed().unwrap();
        canvas.reap_completed().unwrap();
        let texture = canvas.texture_memory().find(|t| t.id == id).unwrap();
        let small = canvas.downscale_target_matches(id, (SHOWN.0 as u32, SHOWN.1 as u32))
            && texture.bytes < (BUFFER.0 * BUFFER.1 * 4) as usize / 3;

        (small, canvas.dump().unwrap())
    }
}

/// A window that drew once and went quiet must not keep its buffer-size texture while
/// nobody sees it. Shown again, it looks as if its commit had chosen the small one.
#[stilra_unit::test]
fn a_quiet_hidden_window_gives_up_its_buffer_size_texture() {
    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());

    let mut committed = Scene::new(&graphics);
    committed.window().scaling.downscale.active = true;
    let (small, chosen_by_commit) = committed.draw();
    assert!(small);
    let colours: HashSet<_> = chosen_by_commit.as_chunks::<4>().0.iter().collect();
    assert!(colours.len() > 100_000, "the window is not on screen");

    let mut scene = Scene::new(&graphics);
    let screen = scene.state.bounds();

    // The one commit of a window that then only waits.
    let now = stilra_sys::time::monotonic_ns();
    scene.window().scaling.downscale = Choice::committed_at(now);
    assert!(!scene.draw().0 && scene.window().lazy);
    scene.window().rect = None;
    assert!(!scene.draw().0, "too early");

    scene.window().scaling.downscale = Choice::committed_at(now - QUIET_NS);
    assert!(scene.draw().0, "quiet and hidden");

    scene.window().rect = Some(screen);
    let (small, shown) = scene.draw();
    assert!(small && shown == chosen_by_commit);
}

/// The two textures round some colours differently, so a window that did nothing must not
/// change from one to the other while anything shows it.
#[stilra_unit::test]
fn a_quiet_window_in_sight_keeps_its_texture_and_its_pixels() {
    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut scene = Scene::new(&graphics);
    let screen = scene.state.bounds();
    let now = stilra_sys::time::monotonic_ns();
    scene.window().scaling.downscale = Choice::committed_at(now - QUIET_NS);

    // Its first frame uploads the texture.
    let (small, before) = scene.draw();
    assert!(!small && scene.window().lazy);
    let (small, after) = scene.draw();
    assert!(!small && before == after, "on screen");

    scene.window().rect = None;
    scene.window().captured = true;
    assert!(!scene.draw().0, "in a window share or a preview");
    scene.window().captured = false;
    scene.window().visual = Some(crate::animation::Visual {
        tile: screen,
        base: screen,
        clip: None,
        stretch: false,
        opacity: 100,
    });
    assert!(!scene.draw().0, "sliding");
    scene.window().visual = None;

    // This small scene cannot draw the overview, so ask what the decision asks.
    let shown = |state: &State| surface_shown(state, &state.surfaces[1]);
    assert!(!shown(&scene.state));
    let id = scene.window().id;
    scene.state.model.insert_with_geometry(id, None, None);
    scene.state.cycle_overview();
    assert!(shown(&scene.state), "in the overview");
}
