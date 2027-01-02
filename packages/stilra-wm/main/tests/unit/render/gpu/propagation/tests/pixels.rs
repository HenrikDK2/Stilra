use super::equivalence::resize;
use super::*;

use std::rc::Rc;
use stilra_sys_vulkan::vk::{Canvas, Device, QuadPipelines};

pub(crate) mod commits;
pub(crate) mod evidence;
pub(crate) mod hidden;
pub(crate) mod reference_scene;
pub(crate) mod transitions;
pub(crate) mod wallpaper;
pub(crate) mod window;

fn render(
    state: &State,
    canvas: &mut Canvas,
    caches: &mut BlurCaches,
    source: u32,
    changed: Option<Rect>,
) -> Vec<u8> {
    render_frame(state, canvas, caches, source, changed, false)
}

fn render_frame(
    state: &State,
    canvas: &mut Canvas,
    caches: &mut BlurCaches,
    source: u32,
    changed: Option<Rect>,
    full_stack: bool,
) -> Vec<u8> {
    let mut uploads = canvas.uploads().unwrap();
    for surface in &state.surfaces {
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
            .flat_map(|at| {
                if surface.id != source {
                    return [8, 12, 16, 32];
                }
                let pixel = Rect::new(at % size.w, at / size.w, 1, 1);
                let updated = changed.is_some_and(|rect| rect.clip(pixel) == pixel);
                let alpha = if surface.image.alpha { 128 } else { 255 };
                [
                    (at % 251 * alpha / 255) as u8,
                    (at / 7 % 239 * alpha / 255) as u8,
                    ((if updated { 27 } else { 201 }) * alpha / 255) as u8,
                    alpha as u8,
                ]
            })
            .collect();
        uploads
            .write(surface.id, wm_gpu_scene::scene::area(size), &pixels, &[])
            .unwrap();
    }

    let (backdrops, _) = wm_gpu_scene::effects::prepare(state, &mut uploads, caches).unwrap();
    let mut paint = uploads.paint().unwrap();
    if full_stack {
        let bounds = state.bounds();
        paint
            .overwrite(
                wm_gpu_scene::scene::area(bounds),
                wm_gpu_scene::scene::background(state.desktop_pixel()),
            )
            .unwrap();
        for surface in wm_gpu_scene::effects::scene(state).ordered() {
            wm_gpu_scene::scene::draw(state, &mut paint, surface, bounds, Some(&backdrops), true)
                .unwrap();
        }
    } else {
        wm_gpu_scene::scene::paint(state, &mut paint, &backdrops).unwrap();
    }
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    canvas.dump().unwrap()
}

fn check_committed_damage(graphics: &Rc<QuadPipelines>) {
    for (limited, small_lower) in [(false, false), (true, false), (false, true)] {
        with_scene(4, |state| {
            resize(state, 96);
            for (index, surface) in state.surfaces.iter_mut().enumerate().skip(1) {
                surface.material.effects.blur = (index * 2 + 1) as u16;
                surface.material.effects.frost = 15;
                surface.material.effects.opacity = 75;
                if limited {
                    let mut region = wm_scene::effects::Region::default();
                    region.add(Rect::new(8, 8, 80, 80));
                    surface
                        .material
                        .blur
                        .apply(&region, wm_output::scale::Scale::ONE);
                    surface.material.blur.set_limited(true);
                }
            }
            if small_lower {
                let lower = &mut state.surfaces[1];
                lower.rect = Some(Rect::new(24, 24, 40, 40));
                lower.image.w = 40;
                lower.image.h = 40;
                lower.material.effects.blur = 15;
            }
            let source = state.surfaces[0].id;
            let mut canvas = Canvas::new(graphics.clone(), 96, 96).unwrap();
            let mut fresh = Canvas::new(graphics.clone(), 96, 96).unwrap();
            let mut caches = BlurCaches::default();
            let mut propagation = Propagation::default();
            let bounds = state.bounds();
            state.dirty.clear();
            state.dirty.add(bounds);
            propagation.apply(state, &mut caches);
            let initial = render(state, &mut canvas, &mut caches, source, None);

            let patch = Rect::new(41, 35, 3, 7);
            state.dirty.clear();
            state.dirty.add(patch);
            commit(&mut propagation, state, patch);
            commit(&mut propagation, state, patch);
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
            assert_ne!(initial, updated, "the lower-source update must show");
            let case = match (limited, small_lower) {
                (true, _) => "blur-limited",
                (_, true) => "blur-small",
                _ => "blur-full",
            };
            evidence::assert_pixels(case, 96, 96, &expected, &updated);
        });
    }
}

#[stilra_unit::test]
fn propagated_cached_pixels_match_complete_refiltering() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    if std::env::var_os("STILRA_PIXEL_DIR").is_some() {
        eprintln!("WM pixel renderer: {} ({})", device.name(), device.driver());
    }
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    reference_scene::check(&graphics);
    check_committed_damage(&graphics);
    transitions::check(&graphics);
    hidden::check(&graphics);
    commits::check(&graphics);
    window::check(&graphics);
}
