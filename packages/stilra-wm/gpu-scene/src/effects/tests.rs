use super::*;
use crate::scene;
use crate::scene::area;
use std::rc::Rc;
use stilra_sys_vulkan::vk::{Blurred, Canvas, Device, QuadPipelines};
use wm_core_api::layout::Rect;
use wm_gpu_model::blur::BACKDROP_LIMIT;
use wm_state::State;
use wm_surface_model::look::Backdrop;

fn empty_cache(area: Rect) -> BlurCaches {
    let key = Key {
        area,
        clamp: area,
        radius: 28,
        backdrop: Backdrop::Scene,
        background: [0; 4],
        inactive_outline: stilra_color::Rgba::BLACK,
        hdr_params: None,
    };
    BlurCaches {
        entries: [(1, Entry { key, stale: vec![] })].into(),
        ..Default::default()
    }
}

#[test]
fn stale_containment_and_off_cache_damage_do_not_create_extra_passes() {
    let area = Rect::new(10, 20, 80, 60);
    let broad = Rect::new(20, 30, 40, 30);
    let mut caches = empty_cache(area);
    for rect in [Rect::new(25, 35, 10, 10), broad, broad] {
        caches.stale(1, rect);
    }
    for x in 0..32 {
        caches.stale(1, Rect::new(x, 100, 1, 1));
    }
    assert_eq!(caches.entries[&1].stale, [broad]);

    caches.stale(1, Rect::new(0, 0, 200, 200));
    assert_eq!(caches.entries[&1].stale, [area]);
}

#[test]
fn stale_pruning_preserves_exact_sparse_coverage() {
    let bounds = Rect::new(0, 0, 96, 48);
    let rects = [
        Rect::new(-2, 1, 9, 5),
        Rect::new(2, 2, 2, 2),
        Rect::new(50, 5, 5, 8),
        Rect::new(48, 4, 10, 12),
        Rect::new(89, 39, 12, 12),
        Rect::new(93, 43, 2, 2),
    ];
    let mut caches = empty_cache(bounds);
    for rect in rects {
        caches.stale(1, rect);
    }
    let pending = &caches.entries[&1].stale;
    assert_eq!(pending.len(), 3);
    for y in 0..bounds.h {
        for x in 0..bounds.w {
            let pixel = Rect::new(x, y, 1, 1);
            assert_eq!(
                rects.iter().any(|r| r.clip(pixel) == pixel),
                pending.iter().any(|r| r.clip(pixel) == pixel),
                "coverage at {x},{y}"
            );
        }
    }
}

#[test]
fn backdrop_scratch_releases_peak_capacity_and_invalidated_frames() {
    let mut caches = BlurCaches::default();
    caches.live.push(1);
    caches.recycle(Backdrops::with_capacity(BACKDROP_LIMIT + 1));
    assert!(caches.scratch.is_none());
    caches.recycle(Backdrops::with_capacity(8));
    caches.clear();
    assert!(caches.scratch.is_none());
}

// Use a real frame's handle while valid, without executing extra GPU work.
fn check_scratch(blurred: Blurred) {
    for surfaces in [1, 12] {
        let mut caches = BlurCaches::default();
        caches.live.extend(0..surfaces);
        let mut growing_frames = 0;
        for _ in 0..100 {
            let mut map = caches.take_backdrops();
            assert!(map.is_empty(), "a prior frame's handles escaped");
            let capacity = map.capacity();
            for id in 0..surfaces {
                map.insert(id, blurred);
            }
            growing_frames += usize::from(map.capacity() > capacity);
            caches.recycle(map);
        }
        let reuse = stilra_sys::opt!("vk-backdrop-reuse");
        assert_eq!(growing_frames, if reuse { 1 } else { 100 });

        // A failed prepare or submit drops its detached map without recycling it.
        let mut abandoned = caches.take_backdrops();
        abandoned.insert(0, blurred);
        drop(abandoned);
        assert_eq!(caches.take_backdrops().capacity(), 0);
    }
}

fn render(
    state: &State,
    canvas: &mut Canvas,
    caches: &mut BlurCaches,
    changed: bool,
) -> (Vec<u8>, usize) {
    let mut uploads = canvas.uploads().unwrap();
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
            .flat_map(|i| {
                if index == 0 {
                    let offset = i32::from(changed) * 31;
                    [
                        ((i + offset) % 256) as u8,
                        (i / 9 % 256) as u8,
                        if changed { 137 } else { 177 },
                        255,
                    ]
                } else {
                    [0; 4]
                }
            })
            .collect();
        uploads.write(surface.id, area(size), &pixels, &[]).unwrap();
    }
    let (backdrops, refiltered) = prepare(state, &mut uploads, caches).unwrap();
    assert!(caches.scratch.is_none());
    if !changed {
        check_scratch(backdrops[&state.surfaces[1].id]);
    }

    let mut paint = uploads.paint().unwrap();
    scene::paint_whole(state, &mut paint, &backdrops, Rect::new(0, 0, 96, 48)).unwrap();
    drop(paint.submit().unwrap());
    caches.recycle(backdrops);
    canvas.completed().unwrap();
    (canvas.dump().unwrap(), refiltered)
}

#[test]
fn pruned_backdrop_updates_keep_pixels_and_sampling_borders() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    for surface in &mut state.surfaces {
        surface.rect = Some(Rect::new(0, 0, 96, 48));
        surface.image.w = 96;
        surface.image.h = 48;
        surface.decoration.border = false;
    }
    state.surfaces[0].order.layer = -2;
    state.surfaces[0].image.alpha = false;
    state.surfaces[1].image.alpha = true;
    state.render.effects_enabled = true;
    state.dirty.clear();
    state.dirty.add(Rect::new(0, 0, 96, 48));
    let mut reference = Canvas::new(graphics.clone(), 96, 48).unwrap();
    let mut optimized = Canvas::new(graphics, 96, 48).unwrap();

    for (radius, limited) in [(1, false), (12, false), (28, false), (28, true)] {
        let top = &mut state.surfaces[1];
        top.material.effects.blur = radius;
        let mut region = wm_scene::effects::Region::default();
        region.add(Rect::new(7, 5, 80, 36));
        top.material
            .blur
            .apply(&region, wm_output::scale::Scale::ONE);
        top.material.blur.set_limited(limited);
        let id = top.id;
        let mut old = BlurCaches::default();
        let mut new = BlurCaches::default();
        let initial = render(&state, &mut reference, &mut old, false);
        assert_eq!(initial, render(&state, &mut optimized, &mut new, false));
        if limited {
            // Resize discards effect images and coefficients together; the
            // retained WM cache must still be rebuilt when the GPU cache is new.
            assert!(
                optimized
                    .show(super::area(Rect::new(0, 0, 112, 56)))
                    .unwrap()
            );
            assert!(
                optimized
                    .show(super::area(Rect::new(0, 0, 96, 48)))
                    .unwrap()
            );
        }

        let full = old.entries[&id].key.area;
        let pieces = [
            Rect::new(full.x + 1, full.y + 1, 8, 6),
            Rect::new(full.x + 12, full.y + 7, 8, 6),
            full,
        ];
        // The reference records the formerly redundant small passes before
        // the complete update. The optimized path needs only that last pass.
        old.entries.get_mut(&id).unwrap().stale = pieces.to_vec();
        for piece in pieces {
            new.stale(id, piece);
        }
        let capacity = new.entries[&id].stale.capacity();
        let expected = render(&state, &mut reference, &mut old, true);
        let actual = render(&state, &mut optimized, &mut new, true);
        assert_eq!(expected.1, 3);
        assert_eq!(actual.1, 1);
        assert_eq!(actual.0, expected.0, "radius={radius}, limited={limited}");
        assert_ne!(actual.0, initial.0, "the changed backdrop must be visible");
        assert_eq!(new.entries[&id].stale.capacity(), capacity);

        // Both disabling effects and removing the last filter must retire
        // live caches, even when preparation can skip the ordered scene.
        state.render.effects_enabled = limited;
        if limited {
            state.surfaces[1].material.effects.blur = 0;
            state.surfaces[1].material.effects.frost = 0;
        }
        let plain = render(&state, &mut optimized, &mut new, true);
        assert_eq!(plain.1, 0);
        assert!(new.entries.is_empty());
        assert!(new.scratch.is_none());
        assert_eq!(optimized.effect_bytes(), 0);
        state.render.effects_enabled = true;
    }
}
