//! Isolated process proving a window capture of a surface tree allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_thread_allocations};
use wayland_server::protocol::wl_subsurface::WlSubsurface;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource};
use wm_capture_model::window::Window;
use wm_capture_window::{composite::Image, window::ComposeWindow as _};
use wm_commit_model::subsurface::Subsurface;
use wm_core_api::layout::Rect;
use wm_state::State;
use wm_testbed::Scene;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

struct Role;

impl Dispatch<WlSubsurface, Role> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlSubsurface,
        _: <WlSubsurface as Resource>::Request,
        _: &Role,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

#[test]
fn warm_window_composite_does_not_allocate() {
    let mut scene = Scene::new(1);

    for (id, size, color) in [(2, 64, [1, 2, 3, 255]), (3, 16, [4, 5, 6, 128])] {
        let index = scene.surface(0, id);
        let surface = &mut scene.state.surfaces[index];
        surface.mapped = true;
        surface.rect = Some(Rect::new(0, 0, size, size));
        (surface.image.w, surface.image.h) = (size, size);
        surface.image.solid_pixel = Some(color);
    }

    let role = scene.clients[0]
        .0
        .create_resource::<WlSubsurface, Role, State>(&scene.display.handle(), 1, Role)
        .expect("subsurface");
    let parent = scene.state.surfaces[0].obj.clone();
    scene.state.surfaces[1].sub = Some(Box::new(Subsurface {
        role,
        parent,
        sync: true,
        offset: (0, 0),
        next_offset: None,
        place: None,
        place_dirty: false,
        cached: false,
        scale: Default::default(),
        opaque: None,
        input_region: Default::default(),
        buffer: Default::default(),
        lease: None,
        damage: wm_core_api::damage::Damage::new(16, 16),
        callbacks: 0,
    }));

    let bounds = Rect::new(0, 0, 64, 64);
    let mut window = Window::new((scene.state.surfaces[0].id, 0), bounds);
    let mut frame = || {
        window.fresh.add(bounds);
        let surfaces = &scene.state.surfaces;
        let tree = window.members(surfaces, 0, &mut scene.state.scratch.capture_parents);
        let image = window.prepare(surfaces, &tree, 0, false);
        assert!(matches!(image, Image::Staging));
        assert!(window.staging().iter().any(|&byte| byte != 0));
    };

    // The first frames size the staging image and the parent index.
    frame();
    frame();

    let before = allocation_totals();
    count_thread_allocations(true);
    (0..100).for_each(|_| frame());
    count_thread_allocations(false);
    let after = allocation_totals();
    assert_eq!(after, before, "allocations and bytes of 100 frames");
}
