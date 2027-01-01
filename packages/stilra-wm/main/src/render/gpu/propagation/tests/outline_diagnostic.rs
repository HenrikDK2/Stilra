//! An outline-only repaint must reach an unchanged filtered backdrop above it.
use super::equivalence::resize;
use super::*;
use crate::animation::Visual;
use crate::render::animated::Placement;
use crate::render::outline::{Corners, Outline};
use crate::window_management::window::WindowSurface as _;

fn outline_pixels(surface: &Surface, tile: Rect, animated: bool) -> Vec<bool> {
    let mut pixels = vec![false; (tile.w * tile.h) as usize];
    if !surface.decoration.border || surface.outline_color(false)[3] == 0 {
        return pixels;
    }
    let outline = if animated {
        Placement::of(surface).unwrap().outline
    } else {
        Outline::for_surface(surface, tile)
    };
    outline
        .visit(tile, |rect| {
            for y in rect.y..rect.y + rect.h {
                for x in rect.x..rect.x + rect.w {
                    pixels[((y - tile.y) * tile.w + x - tile.x) as usize] = true;
                }
            }
            Ok::<_, ()>(())
        })
        .unwrap();
    pixels
}

fn rounded_source(surface: &mut Surface) {
    surface.image.alpha = true;
    surface.decoration.border = true;
    surface.decoration.indicator.handle = false;
    surface.decoration.tiled_outline = false;
    surface.material.force_opaque = false;
    surface.visual = None;
    surface.content.pixels = None;
    let content = surface.content();
    surface.image.w = content.w;
    surface.image.h = content.h;
    surface.decoration.outline.inactive = [29, 41, 53, 255];
    surface.decoration.border_color = surface.outline_color(false);
    surface.decoration.corners = Corners::detect(surface.geometry_rect(), 8, |x, y| {
        if x == 0 && y == 0 { 0 } else { 255 }
    });
}

#[stilra_unit::test]
fn tiled_outline_change_invalidates_an_unchanged_upper_backdrop() {
    with_scene(1, |state| {
        resize(state, 96);
        let tile = state.bounds();
        let lower = &mut state.surfaces[0];
        rounded_source(lower);
        assert!(lower.border_width() > 0);
        assert_ne!(lower.outline_color(false)[3], 0);
        assert!(Outline::for_surface(lower, tile).rounded());
        let before = outline_pixels(lower, tile, false);
        let buffer = lower.buffer_rect();
        let order: Vec<_> = state.surfaces.iter().map(|surface| surface.id).collect();
        let upper = state.surfaces[1].id;
        let halo = Grid::new(state.surfaces[1].material.effects.blur).halo();
        let (mut propagation, mut caches) = warm(state);

        state.surfaces[0].decoration.tiled_outline = true;
        // damage_arrangement marks output damage for this presentation change;
        // the client has committed no buffer damage to propagate.
        state.dirty.add(tile);
        let lower = &state.surfaces[0];
        assert_eq!(lower.rect, Some(tile));
        assert_eq!(lower.buffer_rect(), buffer);
        assert!(!Outline::for_surface(lower, tile).rounded());
        assert_eq!(
            state
                .surfaces
                .iter()
                .map(|surface| surface.id)
                .collect::<Vec<_>>(),
            order
        );
        assert!(
            state
                .surfaces
                .iter()
                .all(|surface| surface.damage.is_empty())
        );
        let after = outline_pixels(lower, tile, false);
        assert_ne!(before, after, "the rendered inactive border shape changed");
        assert!(cache::key_matches(&caches, state, upper));
        propagation.apply(state, &mut caches);
        let stale = cache::snapshot(&caches)
            .into_iter()
            .find(|(id, _)| *id == upper)
            .unwrap()
            .1;
        println!(
            "{{\"warm_cache_diagnostic\":\"tiled-outline\",\"key_unchanged\":true,\"stale_rectangles\":{}}}",
            stale.len()
        );
        for (index, (old, new)) in before.into_iter().zip(after).enumerate() {
            if old == new {
                continue;
            }
            let pixel = Rect::new(index as i32 % tile.w, index as i32 / tile.w, 1, 1);
            let mut required = vec![expand(pixel, halo).clip(tile)];
            for &rect in &stale {
                required = required
                    .into_iter()
                    .flat_map(|area| area.subtract(rect))
                    .collect();
            }
            assert!(
                required.is_empty(),
                "changed outline pixel {pixel:?} must reach the upper cache"
            );
        }
    });
}

#[stilra_unit::test]
fn unused_corner_changes_leave_geometry_and_upper_cache_unchanged() {
    for inert in ["no-border", "transparent", "handle", "tiled"] {
        with_scene(1, |state| {
            resize(state, 96);
            let tile = state.bounds();
            let source = &mut state.surfaces[0];
            rounded_source(source);
            match inert {
                "no-border" => source.decoration.border = false,
                "transparent" => source.decoration.outline.inactive[3] = 0,
                "handle" => source.decoration.indicator.handle = true,
                "tiled" => source.decoration.tiled_outline = true,
                _ => unreachable!(),
            }
            let content = source.content();
            source.image.w = content.w;
            source.image.h = content.h;
            source.decoration.border_color = source.outline_color(false);
            source.visual = Some(Visual {
                base: tile,
                tile: Rect::new(8, 8, 80, 80),
                opacity: 100,
                clip: None,
                stretch: true,
            });
            if inert == "handle" {
                assert_eq!(source.border_width(), 0);
            }
            let modes = [GeometryMode::Layout, GeometryMode::Animated];
            let before = modes.map(|mode| source.effect_geometry(mode).unwrap());
            let painted = [false, true].map(|animated| outline_pixels(source, tile, animated));
            let old_corners = source.decoration.corners;
            let upper = state.surfaces[1].id;
            let (mut propagation, mut caches) = warm(state);

            let source = &mut state.surfaces[0];
            source.decoration.corners = Corners::detect(source.geometry_rect(), 16, |x, y| {
                if x < 4 && y < 4 { 0 } else { 255 }
            });
            assert!(
                source.decoration.corners != old_corners,
                "real change: {inert}"
            );
            let after = modes.map(|mode| source.effect_geometry(mode).unwrap());
            assert!(
                before == after,
                "unused corners must not affect history: {inert}"
            );
            for (index, animated) in [false, true].into_iter().enumerate() {
                assert_eq!(
                    painted[index],
                    outline_pixels(source, tile, animated),
                    "painted shape stays equal: {inert}, animated={animated}"
                );
            }
            assert!(cache::key_matches(&caches, state, upper));
            state.dirty.add(tile);
            propagation.apply(state, &mut caches);
            assert!(
                cache::snapshot(&caches)
                    .iter()
                    .all(|(_, stale)| stale.is_empty())
            );
        });
    }
}
