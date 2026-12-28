//! Coverage can change between clean queries without a surface buffer commit.

use super::*;

fn with_cover(test: impl FnOnce(&mut State)) {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.pointer.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.decoration.border = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }

    state.surfaces[1].frames.committed = 0;
    state.dirty.clear();
    test(&mut state);
}

fn hidden(state: &State, expected: &[u32]) {
    let ids = state.occluded_ids();
    assert_eq!(ids, expected);
    state.callbacks.occlusion.recycle(ids);
}

fn prime(state: &State) {
    hidden(state, &[state.surfaces[0].id]);
    assert!(!state.pending_callbacks());
}

fn damage_then_expose(state: &mut State, query_while_dirty: bool) {
    state.dirty.add(state.bounds());

    if query_while_dirty {
        hidden(state, &[]);
    }

    // Composition can consume damage before a callback query is needed.
    state.dirty.clear();
    hidden(state, &[]);
    assert!(state.pending_callbacks());
}

fn floating(state: &mut State) {
    for surface in &mut state.surfaces {
        surface.order.layer = 0;
        surface.order.root = Some(surface.id);
        state
            .model
            .insert_with_geometry(surface.id, None, surface.rect);
    }
}

#[stilra_unit::test]
fn cached_cover_tracks_model_only_floating_raise() {
    for query_while_dirty in [false, true] {
        with_cover(|state| {
            floating(state);
            prime(state);
            let lower = state.surfaces[0].id;
            let upper = state.surfaces[1].id;
            state.model.focus(lower);
            assert_eq!(state.model.stack().collect::<Vec<_>>(), [upper, lower]);
            damage_then_expose(state, query_while_dirty);
        });
    }
}

#[stilra_unit::test]
fn cached_cover_tracks_exact_floating_root_identity() {
    with_cover(|state| {
        floating(state);
        prime(state);
        state.surfaces[0].order.root = Some(state.surfaces[1].id);
        state.surfaces[1].order.root = Some(state.surfaces[0].id);
        damage_then_expose(state, true);
    });
}

#[stilra_unit::test]
fn cached_cover_tracks_rule_opacity_without_a_buffer_commit() {
    with_cover(|state| {
        state.render.effects_enabled = true;
        prime(state);
        state.surfaces[1].material.effects.opacity = 50;
        damage_then_expose(state, true);
    });
}

#[stilra_unit::test]
fn cached_cover_tracks_changed_content_insets() {
    with_cover(|state| {
        let cover = &mut state.surfaces[1];
        cover.decoration.border = true;
        cover.decoration.indicator.handle = false;
        cover.decoration.border_color[3] = 255;
        cover.image.w = cover.content().w;
        cover.image.h = cover.content().h;
        let content = cover.content();
        assert!(content.w < cover.rect.unwrap().w);
        prime(state);
        state.surfaces[1].decoration.indicator.handle = true;
        assert_ne!(state.surfaces[1].content(), content);
        damage_then_expose(state, true);
    });
}

#[stilra_unit::test]
fn cached_cover_tracks_anchored_buffer_placement() {
    with_cover(|state| {
        let cover = &mut state.surfaces[1];
        cover.decoration.border = true;
        cover.decoration.border_color[3] = 255;
        cover.image.w = cover.content().w;
        cover.image.h = cover.content().h;
        cover.content.pixels = Some(Rect::new(0, 0, cover.image.w - 4, cover.image.h));
        prime(state);
        state.surfaces[1].window.anchor_buffer.0 = true;
        damage_then_expose(state, true);
    });
}

#[stilra_unit::test]
fn cached_cover_tracks_blanked_output_canvas() {
    with_cover(|state| {
        state.surfaces[1].image.alpha = true;
        state.session.idle.outputs_off.push(state.outputs[0].id);
        prime(state);
        state.outputs[0].canvas.x += 1;
        damage_then_expose(state, true);
    });
}

#[stilra_unit::test]
fn dirty_frames_hit_occlusion_cache_without_rebuilding() {
    with_cover(|state| {
        prime(state);
        let cached_key = state
            .callbacks
            .occlusion
            .cached
            .borrow()
            .as_ref()
            .unwrap()
            .0;

        // Typical active-frame damage does not change geometry or stacking: cache hits.
        state.dirty.add(Rect::new(0, 0, 8, 8));
        hidden(state, &[state.surfaces[0].id]);
        assert_eq!(
            state
                .callbacks
                .occlusion
                .cached
                .borrow()
                .as_ref()
                .unwrap()
                .0,
            cached_key
        );

        // Moving the occluder invalidates the cache immediately even while dirty.
        state.surfaces[1].rect = Some(Rect::new(32, 0, 16, 16));
        hidden(state, &[]);
        assert_ne!(
            state
                .callbacks
                .occlusion
                .cached
                .borrow()
                .as_ref()
                .unwrap()
                .0,
            cached_key
        );
    });
}

#[stilra_unit::test]
fn pending_callback_check_early_exits_and_distinguishes_occluded_vs_visible() {
    with_cover(|state| {
        // Zero pending callbacks: early-exit without touching occlusion cache.
        state.surfaces[0].frames.committed = 0;
        state.surfaces[1].frames.committed = 0;
        state.callbacks.occlusion.clear_cache_for_test();
        assert!(state.pending_callback_check().is_none());
        assert!(!state.callbacks.occlusion.cache_populated_for_test());

        // Only occluded surface waiting: returns None after checking occlusion.
        state.surfaces[0].frames.committed = 1;
        assert!(state.pending_callback_check().is_none());
        assert!(state.callbacks.occlusion.cache_populated_for_test());

        // Visible covering surface also waiting: returns callbacks_only=true with cached hidden set.
        state.surfaces[1].frames.committed = 1;
        let check = state
            .pending_callback_check()
            .expect("visible surface needs vblank");
        assert!(check.callbacks_only);
        assert_eq!(check.hidden.as_deref(), Some(&[state.surfaces[0].id][..]));
        check.recycle(state);

        // Commit timing ready requires a full flip (`callbacks_only=false`) without occlusion scan.
        state.callbacks.occlusion.clear_cache_for_test();
        state.surfaces[1].frames.timing.ready = true;
        let check = state
            .pending_callback_check()
            .expect("commit timing needs flip");
        assert!(!check.callbacks_only);
        assert!(check.hidden.is_none());
        assert!(!state.callbacks.occlusion.cache_populated_for_test());
        check.recycle(state);
    });
}
