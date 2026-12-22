//! Warm cache metadata for propagation tests that do not require a Vulkan device.
use super::{BlurCaches, Entry, Key, filtered, scene};
use crate::state::State;
use wm_core::layout::Rect;

pub(in super::super) fn warm(state: &State) -> BlurCaches {
    let bounds = state.bounds();
    let mut caches = BlurCaches::default();
    for surface in scene(state)
        .ordered()
        .filter(|surface| filtered(state.render.effects_enabled, surface))
    {
        let clamp = surface
            .blur_bounds()
            .map_or(bounds, |region| region.clip(bounds));
        let key = Key {
            area: surface.buffer_rect().clip(surface.content()).clip(clamp),
            clamp,
            radius: surface.material.effects.blur,
            backdrop: surface.material.backdrop,
            background: state.desktop_pixel(),
            inactive_outline: state.style.theme.outline_inactive,
        };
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
