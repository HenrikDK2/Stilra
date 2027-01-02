use crate::render::gpu::effects::propagation_test_support as cache;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface::WlSurface;
use wm::testing::internals::user_data::Data;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;
use wm_compose::propagation::PropagationTrack;
use wm_core::layout::Rect;
use wm_gpu_model::blur::BlurCaches;
use wm_gpu_model::propagation::Propagation;
use wm_gpu_paint::backdrop_rules::{expand, filtered};
use wm_scene::effects::{EffectsSurface as _, GeometryMode, Grid};
use wm_scene::fill::FillState as _;
use wm_state::{State, Surface};
use wm_window_ops::lifecycle::LifecycleState as _;

pub(crate) mod completion;
pub(crate) mod diagnostics;
pub(crate) mod equivalence;
pub(crate) mod hidden;
pub(crate) mod hidden_lifecycle;
pub(crate) mod history;
pub(crate) mod outline_diagnostic;
pub(crate) mod pixels;
pub(crate) mod randomized;
pub(crate) mod scaling;
pub(crate) mod transitions;

fn with_scene(filters: usize, run: impl FnOnce(&mut State)) {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let owner = state.surfaces[0].obj.client().unwrap();
    for _ in state.surfaces.len()..filters + 1 {
        let surface = owner
            .create_resource::<WlSurface, _, State>(&display.handle(), 6, Data(()))
            .unwrap();
        state.new_surface(surface);
    }
    let bounds = state.bounds();
    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.mapped = true;
        surface.rect = (index <= filters).then_some(bounds);
        surface.image.w = bounds.w;
        surface.image.h = bounds.h;
        surface.image.alpha = index != 0;
        surface.decoration.border = false;
        surface.order.layer = if index == 0 { -2 } else { 0 };
        surface.material.effects.blur = if index == 0 { 0 } else { 12 };
        surface.damage.clear();
    }
    state.render.effects_enabled = filters != 0;
    run(&mut state);
}

fn warm(state: &mut State) -> (Propagation, BlurCaches) {
    let mut propagation = Propagation::default();
    let mut caches = cache::warm(state);
    propagation.apply(state, &mut caches);
    propagation.changes = Vec::new();
    propagation.full_tiles = Vec::new();
    state.dirty.clear();
    cache::clear_stale(&mut caches);
    (propagation, caches)
}

fn commit(propagation: &mut Propagation, state: &mut State, rect: Rect) {
    let bottom = &mut state.surfaces[0];
    bottom.damage.add(rect);
    propagation.commit(bottom);
    bottom.damage.clear();
}

#[stilra_unit::test]
fn repeated_full_tile_invalidations_do_not_grow_transitively() {
    with_scene(12, |state| {
        let (mut propagation, mut caches) = warm(state);
        let bounds = state.bounds();
        commit(&mut propagation, state, bounds);
        propagation.apply(state, &mut caches);
        assert_eq!(state.dirty.iter().collect::<Vec<_>>(), [bounds]);
        for (_, stale) in cache::snapshot(&caches) {
            assert_eq!(stale, [bounds]);
        }
        assert!(
            propagation.changes.capacity() <= 32,
            "one rectangle per source should suffice; retained {} entries",
            propagation.changes.capacity()
        );
    });
}

#[stilra_unit::test]
fn commit_full_invalidates_filtered_backdrop_without_surface_damage() {
    with_scene(1, |state| {
        let (mut propagation, mut caches) = warm(state);
        let bounds = state.bounds();
        assert!(state.surfaces[0].damage.is_empty());
        propagation.commit_full(&state.surfaces[0]);
        propagation.apply(state, &mut caches);
        assert_eq!(state.dirty.iter().collect::<Vec<_>>(), [bounds]);
        assert_eq!(
            cache::snapshot(&caches),
            [(state.surfaces[1].id, vec![bounds])]
        );
    });
}
