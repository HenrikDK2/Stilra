use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;

pub(super) fn check(graphics: &Rc<QuadPipelines>) {
    for (record_commit, composed_hidden, sources) in [
        (true, false, 1),
        (true, true, 1),
        (false, false, 1),
        (true, false, 2),
    ] {
        with_scene(sources, |state| {
            resize(state, 96);
            for source in &mut state.surfaces[..sources] {
                source.material.effects.blur = 0;
            }
            state.surfaces[sources].material.effects.blur = 3;
            state.surfaces[sources].material.effects.opacity = 75;
            state.surfaces[sources].material.effects.frost = 15;
            let source = state.surfaces[0].id;
            let upper = state.surfaces[sources].id;
            let bounds = state.bounds();
            let geometry: Vec<_> = state
                .surfaces
                .iter()
                .map(|s| s.effect_geometry(GeometryMode::Animated))
                .collect();
            let mut canvas = Canvas::new(graphics.clone(), 96, 96).unwrap();
            let mut fresh = Canvas::new(graphics.clone(), 96, 96).unwrap();
            let mut caches = BlurCaches::default();
            let mut propagation = Propagation::default();
            state.dirty.add(bounds);
            propagation.apply(state, &mut caches);
            let initial = render(state, &mut canvas, &mut caches, source, None);
            assert!(cache::key_matches(&caches, state, upper));

            for surface in &mut state.surfaces {
                surface.rect = None;
            }
            state.render.effects_enabled = false;
            let patch = Rect::new(32, 36, 12, 10);
            if record_commit {
                commit(&mut propagation, state, patch);
                for lower in &mut state.surfaces[1..sources] {
                    lower.damage.add(patch);
                    propagation.commit(lower);
                    lower.damage.clear();
                }
            }
            if composed_hidden {
                state.dirty.add(bounds);
                propagation.apply(state, &mut caches);
                render(state, &mut canvas, &mut caches, source, Some(patch));
                assert!(cache::snapshot(&caches).is_empty());
            }
            for surface in &mut state.surfaces {
                surface.rect = Some(bounds);
            }
            state.render.effects_enabled = true;
            let restored: Vec<_> = state
                .surfaces
                .iter()
                .map(|s| s.effect_geometry(GeometryMode::Animated))
                .collect();
            assert!(geometry == restored);
            if !composed_hidden {
                assert!(cache::key_matches(&caches, state, upper));
            }
            state.dirty.clear();
            state.dirty.add(bounds);
            propagation.apply(state, &mut caches);
            let updated = render(state, &mut canvas, &mut caches, source, Some(patch));

            state.dirty.clear();
            state.dirty.add(bounds);
            let expected = render(
                state,
                &mut fresh,
                &mut BlurCaches::default(),
                source,
                Some(patch),
            );
            assert_ne!(initial, expected, "the hidden content change must show");
            if record_commit {
                let case = match (composed_hidden, sources) {
                    (true, _) => "hidden-composed",
                    (_, 1) => "hidden-reveal",
                    _ => "hidden-multiple",
                };
                super::evidence::assert_pixels(case, 96, 96, &expected, &updated);
            } else {
                // Re-uploading the source alone must not refresh the upper
                // backdrop: this deliberately missing witness must be visible.
                assert_ne!(updated, expected, "the fixture must detect a lost witness");
            }
        });
    }
}
