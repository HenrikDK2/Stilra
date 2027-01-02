//! An opaque app obscures the wallpaper. Its changing white capsule must
//! update the blur while damage behind the opaque app stays hidden.
use super::*;
use wm_commit_dmabuf::renderer_damage::PropagationCommit;
use wm_output::scale::Scale;
use wm_render::commit_damage::DamageStateOps as _;

const WINDOW: Rect = Rect {
    x: 2,
    y: 2,
    w: 92,
    h: 92,
};

#[derive(Clone, Copy, Default)]
struct Content {
    capsule: bool,
    white: bool,
}

impl Content {
    fn middle(self, x: i32, y: i32) -> [u8; 4] {
        let dx = x - x.clamp(26, 69);
        let dy = y - 48;
        let inside = self.capsule && dx * dx + dy * dy < 14 * 14;
        let value = if inside { 255 } else { 0 };
        [value, value, value, 255]
    }

    // Premultiplied #14161ced over a flat black or white wallpaper. Each
    // white channel contributes exactly 255 - 237, independent of the kernel.
    fn expected(self, left: i32) -> Vec<u8> {
        let extra = if self.white { 18 } else { 0 };
        let mut pixels = Vec::new();
        for y in 0..96 {
            for x in 0..96 {
                let color = if (left..left + 92).contains(&x) && (2..94).contains(&y) {
                    [26 + extra, 20 + extra, 19 + extra, 255]
                } else {
                    self.middle(x, y)
                };
                pixels.extend_from_slice(&color);
            }
        }
        pixels
    }

    fn render(
        self,
        state: &State,
        canvas: &mut Canvas,
        caches: &mut BlurCaches,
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
            let pixels: Vec<_> = (0..size.w * size.h)
                .flat_map(|at| match index {
                    0 if self.white => [255; 4],
                    0 => [0, 0, 0, 255],
                    1 => self.middle(at % size.w, at / size.w),
                    _ => [26, 20, 19, 237],
                })
                .collect();
            uploads
                .write(surface.id, wm_gpu_scene::scene::area(size), &pixels, &[])
                .unwrap();
        }

        let (backdrops, refilters) =
            wm_gpu_scene::effects::prepare(state, &mut uploads, caches).unwrap();
        let mut paint = uploads.paint().unwrap();
        let window = &state.surfaces[2];
        assert_eq!(
            paint.can_frost(&backdrops[&window.id], window.id),
            window.material.backdrop != wm_scene::effects::Backdrop::Scene,
            "only smooth backdrops use the fused shader"
        );
        wm_gpu_scene::scene::paint(state, &mut paint, &backdrops).unwrap();
        drop(paint.submit().unwrap());
        canvas.completed().unwrap();
        (canvas.dump().unwrap(), refilters)
    }
}

fn configure(state: &mut State) {
    resize(state, 96);
    state.surfaces[0].layer_shell.namespace = "wallpaper".into();
    let middle = &mut state.surfaces[1];
    middle.image.alpha = false;
    middle.material.effects.blur = 0;
    let window = &mut state.surfaces[2];
    window.material.backdrop = wm_scene::effects::Backdrop::Window;
    window.rect = Some(WINDOW);
    window.image.w = WINDOW.w;
    window.image.h = WINDOW.h;
    window.material.effects.blur = 28;
    let mut region = wm_scene::effects::Region::default();
    region.add(Rect::new(0, 0, 80, 80));
    window.material.blur.apply(&region, Scale::from_120(138));
    window.material.blur.set_limited(true);
}

fn update(state: &mut State, propagation: &mut Propagation, index: usize, patch: Rect) {
    state.dirty.clear();
    state.surfaces[index].damage.add(patch);
    state.damage_committed_surface(index);
    propagation.commit(&state.surfaces[index]);
    state.surfaces[index].damage.clear();
}

pub(super) fn check(graphics: &Rc<QuadPipelines>) {
    with_scene(2, |state| check_gap(state, graphics));
    with_scene(2, |state| {
        configure(state);
        let bounds = state.bounds();
        let mut canvas = Canvas::new(graphics.clone(), 96, 96).unwrap();
        let mut caches = BlurCaches::default();
        let mut propagation = Propagation::default();
        let mut content = Content::default();
        state.dirty.add(bounds);
        propagation.apply(state, &mut caches);
        let (initial, _) = content.render(state, &mut canvas, &mut caches);

        content.capsule = true;
        update(state, &mut propagation, 1, Rect::new(12, 34, 72, 28));
        propagation.apply(state, &mut caches);
        let (capsule, refilters) = content.render(state, &mut canvas, &mut caches);
        let mut fresh = Canvas::new(graphics.clone(), 96, 96).unwrap();
        state.dirty.add(bounds);
        let (reference, _) = content.render(state, &mut fresh, &mut BlurCaches::default());
        evidence::assert_pixels("window-capsule", 96, 96, &reference, &capsule);
        assert!(capsule != initial && refilters > 0);
        assert!(capsule[(48 * 96 + 40) * 4] > capsule[(8 * 96 + 40) * 4]);
        content.white = true;
        update(state, &mut propagation, 0, bounds);
        propagation.apply(state, &mut caches);
        let (bright, refilters) = content.render(state, &mut canvas, &mut caches);
        evidence::assert_pixels("window-wallpaper", 96, 96, &capsule, &bright);
        assert_eq!(refilters, 0, "wallpaper is hidden by the opaque app");

        let mut settled = bright;
        for (opacity, modifier) in [(0, 100), (50, 100), (100, 100), (100, 50), (99, 50)] {
            state.surfaces[2].material.effects.opacity = modifier;
            state.surfaces[2].visual = Some(wm_view_model::animation_path::Visual {
                tile: WINDOW,
                base: WINDOW,
                clip: None,
                stretch: false,
                opacity,
            });
            state.dirty.clear();
            state.dirty.add(bounds);
            propagation.apply(state, &mut caches);
            let (frame, _) = content.render(state, &mut canvas, &mut caches);
            if opacity == 100 && modifier == 50 {
                settled = frame;
                continue;
            }
            for (y, below) in [(8, 0), (48, 255)] {
                let at = (96 * y + 40) * 4;
                for i in 0..3 {
                    let tint = i32::from(settled[at + i]);
                    let expected =
                        (below * (100 - i32::from(opacity)) + tint * i32::from(opacity)) / 100;
                    assert!((i32::from(frame[at + i]) - expected).abs() <= 1);
                }
            }
        }
        state.surfaces[2].material.effects.opacity = 100;
        state.surfaces[2].visual = None;
        let moved = Rect::new(-24, 2, 92, 92);
        state.surfaces[2].rect = Some(moved);
        state.dirty.clear();
        state.dirty.add(WINDOW);
        state.dirty.add(moved);
        propagation.apply(state, &mut caches);
        let (clipped, _) = content.render(state, &mut canvas, &mut caches);
        state.dirty.add(bounds);
        let (reference, _) = content.render(state, &mut fresh, &mut BlurCaches::default());
        evidence::assert_pixels("window-clipped", 96, 96, &reference, &clipped);

        // Keep the same cache, geometry and blur radius. Only the smoothing policy changes.
        state.surfaces[2].material.backdrop = wm_scene::effects::Backdrop::Scene;
        state.dirty.clear();
        state.dirty.add(bounds);
        propagation.apply(state, &mut caches);
        let (live, _) = content.render(state, &mut canvas, &mut caches);
        let (reference, _) = content.render(state, &mut fresh, &mut BlurCaches::default());
        evidence::assert_pixels("window-live", 96, 96, &reference, &live);
        assert!(live[(48 * 96 + 40) * 4] > live[(8 * 96 + 40) * 4]);
    });
}

// A segmented live surface must paint the client exactly once, including
// unfiltered gaps. Both variants use the same clamp and output-space grid.
fn check_gap(state: &mut State, graphics: &Rc<QuadPipelines>) {
    configure(state);
    state.surfaces[2].material.backdrop = wm_scene::effects::Backdrop::Smooth;
    let bounds = state.bounds();
    let mut canvas = Canvas::new(graphics.clone(), 96, 96).unwrap();
    let mut caches = BlurCaches::default();
    let mut propagation = Propagation::default();
    let content = Content {
        capsule: true,
        white: false,
    };
    state.dirty.add(bounds);
    propagation.apply(state, &mut caches);
    let (mut expected, _) = content.render(state, &mut canvas, &mut caches);

    let mut region = wm_scene::effects::Region::default();
    region.add(Rect::new(0, 0, 40, 92));
    region.add(Rect::new(52, 0, 40, 92));
    state.surfaces[2].material.blur.apply(&region, Scale::ONE);
    state.dirty.clear();
    state.dirty.add(bounds);
    propagation.apply(state, &mut caches);
    let (split, _) = content.render(state, &mut canvas, &mut caches);
    assert!(
        expected != split,
        "the middle gap should reveal a sharp edge"
    );
    for y in 2..94 {
        for x in 42..54 {
            let at = ((96 * y + x) * 4) as usize;
            let extra = if content.middle(x, y)[0] == 255 {
                18
            } else {
                0
            };
            expected[at..at + 4].copy_from_slice(&[26 + extra, 20 + extra, 19 + extra, 255]);
        }
    }
    evidence::assert_pixels("window-gap", 96, 96, &expected, &split);

    update(state, &mut propagation, 1, Rect::new(12, 34, 72, 28));
    propagation.apply(state, &mut caches);
    let black = Content::default();
    let (cleared, passes) = black.render(state, &mut canvas, &mut caches);
    assert!(passes > 0, "live blur must refilter after a client commit");
    evidence::assert_pixels("window-live-update", 96, 96, &black.expected(2), &cleared);
}

#[stilra_unit::test]
fn direct_wallpaper_requires_one_unobstructed_source() {
    with_scene(2, |state| {
        configure(state);
        let id = state.surfaces[0].id;
        let target = state.surfaces[2].id;
        assert!(wm_gpu_scene::scene::opaque_wallpaper(state, target, WINDOW).is_none());
        state.surfaces[1].rect = Some(Rect::new(94, 0, 96, 96));
        assert_eq!(
            wm_gpu_scene::scene::opaque_wallpaper(state, target, WINDOW),
            Some((id, state.bounds()))
        );
        state.surfaces[0].material.effects.opacity = 99;
        assert!(wm_gpu_scene::scene::opaque_wallpaper(state, target, WINDOW).is_none());
        state.surfaces[0].material.effects.opacity = 100;
        state.surfaces[0].image.alpha = true;
        assert!(wm_gpu_scene::scene::opaque_wallpaper(state, target, WINDOW).is_none());
        state.surfaces[0].image.alpha = false;
        let other = &mut state.surfaces[1];
        other.order.layer = -2;
        other.layer_shell.namespace = "wallpaper".into();
        other.rect = Some(Rect::new(93, 0, 96, 96));
        assert!(wm_gpu_scene::scene::opaque_wallpaper(state, target, WINDOW).is_none());
        state.surfaces[1].rect = Some(Rect::new(94, 0, 96, 96));
        assert!(wm_gpu_scene::scene::opaque_wallpaper(state, target, WINDOW).is_some());
        state.surfaces[0].image.w = 93;
        assert!(wm_gpu_scene::scene::opaque_wallpaper(state, target, WINDOW).is_none());
    });
}
