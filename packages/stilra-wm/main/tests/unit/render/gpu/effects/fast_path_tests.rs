//! Unit tests for `effects::prepare` fast-paths (GPU-free and Lavapipe-safe).
use stilra_sys_vulkan::vk::Uploads;
use wm_core::layout::Rect;
use wm_gpu_scene::effects::caches::{Entry, Key, LiveCaches as _, SurfaceKey as _};
use wm_gpu_scene::effects::*;
use wm_gpu_scene::scene::area;
use wm_scene::effects::Backdrop;
use wm_state::State;

use std::rc::Rc;
use stilra_journey::testing::scene::Scene as TestScene;
use stilra_sys_vulkan::vk::{Canvas, Device, QuadPipelines};

fn make_filtered_surface(state: &mut State, index: usize, rect: Rect, layer: i8, blur: u16) {
    let surface = &mut state.surfaces[index];
    surface.rect = Some(rect);
    surface.mapped = true;
    surface.image.w = rect.w;
    surface.image.h = rect.h;
    surface.image.alpha = true;
    surface.order.layer = layer;
    surface.decoration.border = false;
    surface.material.effects.blur = blur;
}

struct SyncFixture {
    builder: TestScene,
    wall: usize,
    panel: usize,
    notif: usize,
    app: usize,
    panel_id: u32,
    notif_id: u32,
    caches: BlurCaches,
}

fn sync_live_fixture() -> SyncFixture {
    let mut builder = TestScene::new(1);
    let wall = builder.surface(0, 1);
    let panel = builder.surface(0, 2);
    let notif = builder.surface(0, 3);
    let app = builder.surface(0, 4);
    let state = &mut builder.state;
    state.render.effects_enabled = true;

    let full = Rect::new(0, 0, 96, 48);
    state.surfaces[wall].rect = Some(full);
    state.surfaces[wall].order.layer = -2;
    state.surfaces[app].rect = Some(Rect::new(0, 10, 96, 38));
    state.surfaces[app].order.layer = 0;
    make_filtered_surface(state, panel, Rect::new(0, 0, 96, 10), 1, 16);
    make_filtered_surface(state, notif, Rect::new(48, 12, 40, 20), 2, 12);

    let panel_id = state.surfaces[panel].id;
    let notif_id = state.surfaces[notif].id;
    let mut caches = BlurCaches::default();
    let key = Key::for_surface(state, &state.surfaces[panel], state.bounds());
    for id in [999, panel_id, notif_id] {
        caches.entries.insert(
            id,
            Entry {
                key,
                stale: Vec::new(),
            },
        );
    }

    SyncFixture {
        builder,
        wall,
        panel,
        notif,
        app,
        panel_id,
        notif_id,
        caches,
    }
}

#[stilra_unit::test]
fn sync_live_skips_pruning_when_filtered_set_is_unchanged() {
    let mut f = sync_live_fixture();
    let state = &mut f.builder.state;
    let mut retained: Vec<Vec<u32>> = Vec::new();

    // Frame 1: cold sync prunes dead entries and calls GPU retain once.
    assert!(
        f.caches
            .sync_live(state, scene(state), |live| retained.push(live.to_vec()))
    );
    let mut expected = vec![f.panel_id, f.notif_id];
    expected.sort_unstable();
    assert_eq!(retained, [expected]);
    assert!(!f.caches.entries.contains_key(&999));
    assert!(f.caches.entries.contains_key(&f.panel_id));
    assert!(f.caches.entries.contains_key(&f.notif_id));
    assert_eq!(f.caches.ordered, [f.panel, f.notif]);

    // Frame 2: identical live set skips both HashMap and GPU retain work.
    assert!(
        f.caches
            .sync_live(state, scene(state), |live| retained.push(live.to_vec()))
    );
    assert_eq!(retained.len(), 1);
    assert_eq!(f.caches.ordered, [f.panel, f.notif]);

    // Frame 3: reindexing `state.surfaces` without changing filtered IDs/order
    // updates `ordered` indices while still skipping retain.
    state.surfaces.swap(f.wall, f.app);
    assert!(
        f.caches
            .sync_live(state, scene(state), |live| retained.push(live.to_vec()))
    );
    assert_eq!(retained.len(), 1);
    let ids: Vec<_> = f
        .caches
        .ordered
        .iter()
        .map(|&idx| state.surfaces[idx].id)
        .collect();
    assert_eq!(ids, [f.panel_id, f.notif_id]);
}

#[stilra_unit::test]
fn sync_live_prunes_on_filter_removal_clear_and_disable() {
    let mut f = sync_live_fixture();
    let state = &mut f.builder.state;
    let mut retained: Vec<Vec<u32>> = Vec::new();
    assert!(
        f.caches
            .sync_live(state, scene(state), |live| retained.push(live.to_vec()))
    );

    // Removing blur from `notif` triggers pruning of its entry and GPU cache.
    state.surfaces[f.notif].material.effects.blur = 0;
    assert!(
        f.caches
            .sync_live(state, scene(state), |live| retained.push(live.to_vec()))
    );
    assert_eq!(retained.len(), 2);
    assert_eq!(retained[1], [f.panel_id]);
    assert!(f.caches.entries.contains_key(&f.panel_id));
    assert!(!f.caches.entries.contains_key(&f.notif_id));

    // `clear()` resets sync state so the next frame prunes again.
    f.caches.clear();
    assert!(!f.caches.live_synced);
    assert!(
        f.caches
            .sync_live(state, scene(state), |live| retained.push(live.to_vec()))
    );
    assert_eq!(retained.len(), 3);

    // Disabling effects clears live caches and reports no live backdrops.
    state.render.effects_enabled = false;
    assert!(
        !f.caches
            .sync_live(state, scene(state), |live| retained.push(live.to_vec()))
    );
    assert_eq!(retained.len(), 4);
    assert!(retained[3].is_empty());
    assert!(f.caches.entries.is_empty());
}

#[stilra_unit::test]
fn hdr_params_key_of_matches_params_key() {
    let builder = TestScene::new(1);
    let state = &builder.state;
    assert_eq!(
        wm_gpu_scene::hdr_scene::params_key_of(wm_gpu_scene::hdr_scene::params_if_active(state)),
        wm_gpu_scene::hdr_scene::params_key(state)
    );
}

fn upload_stack(state: &State, uploads: &mut Uploads<'_>, variant: u8) {
    for (index, surface) in state.surfaces.iter().enumerate() {
        let size = Rect::new(0, 0, surface.image.w, surface.image.h);
        uploads
            .texture(
                surface.id,
                size.w as u32,
                size.h as u32,
                surface.image.alpha,
            )
            .unwrap();
        let pixels: Vec<u8> = (0..size.w * size.h)
            .flat_map(|i| match index {
                0 => {
                    let shift = i32::from(variant) * 37;
                    [
                        ((i * 3 + shift) % 256) as u8,
                        ((i / 7 + shift) % 256) as u8,
                        180u8.wrapping_sub(variant * 40),
                        255,
                    ]
                }
                1 => [20, 40, 60, 96],
                _ => [60, 30, 20, 112],
            })
            .collect();
        uploads.write(surface.id, area(size), &pixels, &[]).unwrap();
    }
}

struct StackFrame {
    pixels: Vec<u8>,
    refiltered: usize,
    backdrops: usize,
}

fn render_stack(
    state: &State,
    canvas: &mut Canvas,
    caches: &mut BlurCaches,
    variant: u8,
    paint_whole: bool,
) -> StackFrame {
    let mut uploads = canvas.uploads().unwrap();
    upload_stack(state, &mut uploads, variant);
    let hdr_params = wm_gpu_scene::hdr_scene::params_if_active(state);
    let (backdrops, refiltered) =
        prepare_for_frame(state, hdr_params, &mut uploads, caches).unwrap();
    let backdrop_count = backdrops.len();
    let mut paint = uploads.paint().unwrap();
    let region = Rect::new(0, 0, 96, 48);

    if paint_whole {
        wm_gpu_scene::scene::paint_whole(state, &mut paint, &backdrops, region).unwrap();
    } else {
        wm_gpu_scene::scene::paint_region(state, &mut paint, &backdrops, region).unwrap();
    }

    drop(paint.submit().unwrap());
    caches.recycle(backdrops);
    canvas.completed().unwrap();
    StackFrame {
        pixels: canvas.dump().unwrap(),
        refiltered,
        backdrops: backdrop_count,
    }
}

#[stilra_unit::test]
fn fast_path_reuses_warm_cache_and_preserves_stacked_blur_and_invalidation() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut builder = TestScene::new(1);
    let wall = builder.surface(0, 1);
    let lower = builder.surface(0, 2);
    let upper = builder.surface(0, 3);
    let state = &mut builder.state;
    state.render.effects_enabled = true;

    let full = Rect::new(0, 0, 96, 48);
    state.surfaces[wall].rect = Some(full);
    state.surfaces[wall].mapped = true;
    state.surfaces[wall].image.w = 96;
    state.surfaces[wall].image.h = 48;
    state.surfaces[wall].image.alpha = false;
    state.surfaces[wall].order.layer = -2;
    state.surfaces[wall].decoration.border = false;

    make_filtered_surface(state, lower, Rect::new(0, 0, 64, 48), 0, 16);
    make_filtered_surface(state, upper, Rect::new(24, 8, 56, 32), 1, 12);
    state.surfaces[lower].material.backdrop = Backdrop::Scene;
    state.surfaces[upper].material.backdrop = Backdrop::Scene;
    let lower_id = state.surfaces[lower].id;
    let upper_id = state.surfaces[upper].id;

    let mut reference = Canvas::new(graphics.clone(), 96, 48).unwrap();
    let mut optimized = Canvas::new(graphics, 96, 48).unwrap();
    let mut caches = BlurCaches::default();

    // Frame 1: multi-rect damage builds both stacked blur caches.
    state.dirty.clear();
    state.dirty.add(Rect::new(0, 0, 32, 48));
    state.dirty.add(Rect::new(32, 0, 64, 48));
    let first = render_stack(state, &mut optimized, &mut caches, 0, true);
    let expected = render_stack(state, &mut reference, &mut BlurCaches::default(), 0, true);
    assert_eq!(first.refiltered, 2);
    assert_eq!(first.backdrops, 2);
    assert_eq!(first.pixels, expected.pixels);

    // Frame 2: damage outside both blurred surfaces prepares zero backdrops and zero refilters.
    state.dirty.clear();
    state.dirty.add(Rect::new(84, 0, 12, 48));
    let untouched = render_stack(state, &mut optimized, &mut caches, 0, false);
    assert_eq!(untouched.refiltered, 0);
    assert_eq!(untouched.backdrops, 0);
    assert_eq!(untouched.pixels, expected.pixels);

    // Frame 3: multi-rect damage over both blurred surfaces hits warm fast path (0 refilters).
    state.dirty.clear();
    state.dirty.add(Rect::new(4, 4, 20, 20));
    state.dirty.add(Rect::new(30, 10, 40, 20));
    let warm = render_stack(state, &mut optimized, &mut caches, 0, true);
    assert_eq!(warm.refiltered, 0);
    assert_eq!(warm.backdrops, 2);
    assert_eq!(warm.pixels, expected.pixels);

    // Frame 4: frost changes at reconstruction time without refiltering cached cells.
    state.surfaces[upper].material.effects.frost = 60;
    let frosted = render_stack(state, &mut optimized, &mut caches, 0, true);
    let expected_frosted = render_stack(state, &mut reference, &mut BlurCaches::default(), 0, true);
    assert_eq!(frosted.refiltered, 0);
    assert_eq!(frosted.backdrops, 2);
    assert_eq!(frosted.pixels, expected_frosted.pixels);
    assert_ne!(frosted.pixels, expected.pixels);

    // Frame 5: wallpaper changes under stacked blur -> both refilter cleanly in paint order.
    caches.stale(lower_id, Rect::new(0, 0, 64, 48));
    caches.stale(upper_id, Rect::new(24, 8, 56, 32));
    let updated = render_stack(state, &mut optimized, &mut caches, 1, true);
    let expected_updated = render_stack(state, &mut reference, &mut BlurCaches::default(), 1, true);
    assert_eq!(updated.refiltered, 2);
    assert_eq!(updated.backdrops, 2);
    assert_eq!(updated.pixels, expected_updated.pixels);

    // Frame 6: canvas resize discards GPU caches; warm fast path detects missing GPU cache
    // and rebuilds cleanly through the slow path.
    assert!(optimized.show(area(Rect::new(0, 0, 112, 56))).unwrap());
    assert!(optimized.show(area(Rect::new(0, 0, 96, 48))).unwrap());
    let rebuilt = render_stack(state, &mut optimized, &mut caches, 1, true);
    assert_eq!(rebuilt.refiltered, 2);
    assert_eq!(rebuilt.backdrops, 2);
    assert_eq!(rebuilt.pixels, expected_updated.pixels);
}
