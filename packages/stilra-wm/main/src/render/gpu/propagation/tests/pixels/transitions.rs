use super::*;
use crate::window_management::window::WindowSurface as _;

#[derive(Clone, Copy, Debug)]
enum Change {
    Removal,
    Reorder,
    Replacement,
    Alpha,
    RegionShape,
    Outline,
}

fn configure(state: &mut State, change: Change) {
    resize(state, 96);
    for surface in &mut state.surfaces {
        surface.order.layer = 0;
    }
    // Translucent source content keeps the cached lower surface visible after
    // reordering. Its bytes remain tied to its ID, not its array position.
    state.surfaces[0].image.alpha = true;
    if matches!(change, Change::Replacement) {
        state.surfaces[0].rect = Some(Rect::new(0, 0, 40, 96));
        state.surfaces[0].image.w = 40;
        state.surfaces[2].rect = None;
        state.surfaces[2].image.w = 16;
        state.surfaces[2].material.effects.blur = 0;
    } else if matches!(change, Change::RegionShape) {
        state.surfaces[0].image.alpha = false;
        let source = &mut state.surfaces[1];
        source.material.effects.frost = 35;
        source.material.blur.apply(
            &super::super::history::region(false),
            wm_output::scale::Scale::ONE,
        );
        source.material.blur.set_limited(true);
    } else if matches!(change, Change::Outline) {
        let source = &mut state.surfaces[0];
        source.decoration.border = true;
        source.decoration.indicator.handle = false;
        source.decoration.tiled_outline = false;
        source.decoration.outline.inactive = [224, 112, 32, 255];
        source.decoration.border_color = source.outline_color(false);
        let content = source.content();
        source.image.w = content.w;
        source.image.h = content.h;
        let geometry = source.geometry_rect();
        source.decoration.corners =
            crate::render::outline::Corners::detect(geometry, 24, |x, y| {
                if x < geometry.x + 8 && y < geometry.y + 8 {
                    0
                } else {
                    255
                }
            });
        state.surfaces[1].material.effects.blur = 2;
    }
}

fn change_scene(state: &mut State, change: Change) {
    match change {
        Change::Removal => {
            state.surfaces.remove(0);
        }
        Change::Reorder => state.surfaces.swap(0, 1),
        Change::Replacement => {
            state.surfaces.remove(0);
            state.surfaces[1].rect = Some(Rect::new(80, 0, 16, 96));
            state.surfaces.swap(0, 1);
        }
        Change::Alpha => {
            state.surfaces[0].hints.alpha_modifier.apply(u32::MAX / 2);
        }
        Change::RegionShape => {
            let source = &mut state.surfaces[1];
            let bounds = source.blur_bounds();
            source.material.blur.apply(
                &super::super::history::region(true),
                wm_output::scale::Scale::ONE,
            );
            assert_eq!(source.blur_bounds(), bounds);
        }
        Change::Outline => state.surfaces[0].decoration.tiled_outline = true,
    }
}

pub(super) fn check(graphics: &Rc<QuadPipelines>) {
    for change in [
        Change::Removal,
        Change::Reorder,
        Change::Replacement,
        Change::Alpha,
        Change::RegionShape,
        Change::Outline,
    ] {
        let filters = if matches!(change, Change::Replacement | Change::RegionShape) {
            2
        } else {
            1
        };
        with_scene(filters, |state| {
            configure(state, change);
            let source = state.surfaces[0].id;
            let bounds = state.bounds();
            let mut canvas = Canvas::new(graphics.clone(), 96, 96).unwrap();
            let mut fresh = Canvas::new(graphics.clone(), 96, 96).unwrap();
            let mut caches = BlurCaches::default();
            let mut propagation = Propagation::default();
            state.dirty.add(bounds);
            propagation.apply(state, &mut caches);
            let initial = render(state, &mut canvas, &mut caches, source, None);

            change_scene(state, change);
            assert!(
                state
                    .surfaces
                    .iter()
                    .all(|surface| surface.damage.is_empty())
            );
            // Full output damage isolates warm-cache invalidation. Every live
            // buffer keeps the same ID, dimensions and bytes across this step.
            state.dirty.clear();
            state.dirty.add(bounds);
            propagation.apply(state, &mut caches);
            let updated = render(state, &mut canvas, &mut caches, source, None);

            state.dirty.clear();
            state.dirty.add(bounds);
            let expected = render(state, &mut fresh, &mut BlurCaches::default(), source, None);
            assert_ne!(initial, updated, "visible change: {change:?}");
            let case = match change {
                Change::Removal => "removal",
                Change::Reorder => "reorder",
                Change::Replacement => "replacement",
                Change::Alpha => "alpha",
                Change::RegionShape => "region-shape",
                Change::Outline => "outline",
            };
            super::evidence::assert_pixels(case, 96, 96, &expected, &updated);
        });
    }
}
