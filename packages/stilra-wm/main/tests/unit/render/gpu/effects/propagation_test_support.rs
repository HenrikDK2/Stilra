//! Warm cache metadata for propagation tests that do not require a Vulkan device.
use wm_core::layout::Rect;
use wm_gpu_scene::effects::caches::{Entry, Key, SurfaceKey as _};
use wm_gpu_scene::effects::{BlurCaches, filtered};
use wm_state::State;

pub(in super::super) fn warm(state: &State) -> BlurCaches {
    let bounds = state.bounds();
    let mut caches = BlurCaches::default();
    for surface in wm_gpu_scene::effects::scene(state)
        .ordered()
        .filter(|surface| filtered(state.render.effects_enabled, surface))
    {
        let key = Key::for_surface(state, surface, bounds);
        caches.entries.insert(
            surface.id,
            Entry {
                key,
                stale: Vec::new(),
            },
        );
    }
    caches
}

#[stilra_unit::test]
fn warmed_filter_metadata_covers_the_animated_and_resting_tiles() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let index = scene.surface(0, 4);
    let state = &mut scene.state;
    state.render.effects_enabled = true;
    let surface = &mut state.surfaces[index];
    let base = Rect::new(4, 4, 8, 8);
    let tile = Rect::new(18, 4, 8, 8);
    let id = surface.id;

    surface.rect = Some(base);
    surface.mapped = true;
    surface.image.w = 8;
    surface.image.h = 8;
    surface.image.alpha = true;
    surface.material.effects.blur = 9;
    surface.visual = Some(wm_view_model::animation_path::Visual {
        tile,
        base,
        clip: None,
        opacity: 100,
        stretch: false,
    });
    let caches = warm(state);
    assert_eq!(caches.entries[&id].key.area, base.union(tile));
}

pub(in super::super) fn snapshot(caches: &BlurCaches) -> Vec<(u32, Vec<Rect>)> {
    let mut entries: Vec<_> = caches
        .entries
        .iter()
        .map(|(&id, entry)| (id, entry.stale.clone()))
        .collect();
    entries.sort_by_key(|(id, _)| *id);
    entries
}

pub(in super::super) fn clear_stale(caches: &mut BlurCaches) {
    for entry in caches.entries.values_mut() {
        entry.stale.clear();
    }
}

pub(in super::super) fn omit(caches: &mut BlurCaches, id: u32) {
    caches.entries.remove(&id);
}

pub(in super::super) fn key_matches(caches: &BlurCaches, state: &State, id: u32) -> bool {
    let current = warm(state);
    caches.entries.get(&id).is_some_and(|old| {
        current
            .entries
            .get(&id)
            .is_some_and(|entry| old.key == entry.key)
    })
}
