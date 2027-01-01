use crate::render::fill::FillState as _;
mod subsurface;

use super::{
    super::{
        effects::{self, Backdrops},
        scene,
    },
    Visible, cover, pixels,
};
use crate::{animation::Visual, render::animated::Placement};
use wm_core::layout::Rect;

fn placed(surface: &crate::state::Surface) -> (i8, &crate::state::Surface, Placement) {
    (0, surface, Placement::of(surface).unwrap())
}

#[stilra_unit::test]
fn full_opacity_resize_culls_pixels_under_its_drawn_image() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();

    let damage = Rect::new(0, 0, 1920, 1080);
    let base = Rect::new(1100, 0, 820, 1080);
    let tile = Rect::new(100, 70, 940, 910);
    let surface = &mut state.surfaces[0];
    surface.rect = Some(base);
    surface.image.w = 1375;
    surface.image.h = 715;
    surface.image.alpha = false;
    surface.image.solid_pixel = None;
    surface.decoration.border = false;
    surface.visual = Some(Visual {
        base,
        tile,
        opacity: 100,
        clip: None,
        stretch: true,
    });
    let mut visibility = Visible::default();
    let backdrops = Backdrops::new();
    visibility.compute(&state, &[placed(&state.surfaces[0])], damage, &backdrops);
    assert_eq!(
        visibility.open.iter().copied().map(pixels).sum::<u64>(),
        1_218_200
    );
    assert!(
        visibility
            .open
            .iter()
            .all(|rect| rect.clip(tile).is_empty())
    );

    state.surfaces[0].visual.as_mut().unwrap().opacity = 99;
    visibility.compute(&state, &[placed(&state.surfaces[0])], damage, &backdrops);
    assert_eq!(visibility.open, [damage]);

    state.surfaces[0].visual.as_mut().unwrap().opacity = 100;
    state.surfaces[0].image.alpha = true;
    visibility.compute(&state, &[placed(&state.surfaces[0])], damage, &backdrops);
    assert_eq!(visibility.open, [damage]);
}

#[stilra_unit::test]
fn adjacent_opaque_surfaces_cover_damage_as_a_union() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let damage = Rect::new(0, 0, 96, 48);
    let left = Rect::new(0, 0, 48, 48);
    let right = Rect::new(48, 0, 48, 48);
    for (surface, tile) in state.surfaces.iter_mut().zip([left, right]) {
        surface.rect = Some(tile);
        surface.image.w = tile.w;
        surface.image.h = tile.h;
    }

    let stack = [
        (
            0,
            &state.surfaces[0],
            Placement::of(&state.surfaces[0]).unwrap(),
        ),
        (
            0,
            &state.surfaces[1],
            Placement::of(&state.surfaces[1]).unwrap(),
        ),
    ];
    let mut visibility = Visible::default();
    visibility.compute(&state, &stack, damage, &Backdrops::new());
    assert!(visibility.open.is_empty());
    assert_eq!(visibility.first, Some(0));
    assert_eq!(visibility.of(0), [left]);
    assert_eq!(visibility.of(1), [right]);
}

#[stilra_unit::test]
fn occlusion_preserves_vulkan_pixels_during_fractional_resize_and_effects() {
    use std::rc::Rc;
    use stilra_sys_vulkan::vk::{Canvas, Device, QuadPipelines};

    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let damage = Rect::new(0, 0, 96, 48);
    let base = Rect::new(48, 0, 48, 48);
    let tile = Rect::new(-7, 5, 65, 36);
    let [bottom, top] = state.surfaces.as_mut_slice() else {
        panic!("the fixture has two surfaces");
    };
    bottom.rect = Some(damage);
    bottom.image.w = damage.w;
    bottom.image.h = damage.h;
    top.rect = Some(base);
    top.image.w = 29;
    top.image.h = 19;
    top.decoration.border = true;
    top.decoration.border_color = [255, 215, 25, 255];
    top.visual = Some(Visual {
        base,
        tile,
        opacity: 100,
        clip: None,
        stretch: true,
    });

    state.dirty.clear();
    state.dirty.add(damage);
    for (alpha, opacity, blur, matte) in [
        (false, 100, 0, false),
        (true, 100, 0, false),
        (false, 90, 0, false),
        (true, 100, 12, false),
        (true, 90, 0, true),
    ] {
        state.render.effects_enabled = blur != 0 || matte;
        let top = &mut state.surfaces[1];
        top.image.alpha = alpha;
        top.material.effects.blur = blur;
        top.material.force_opaque = matte;
        top.visual.as_mut().unwrap().opacity = opacity;

        let render = |culled: bool| {
            let mut canvas =
                Canvas::new(graphics.clone(), damage.w as u32, damage.h as u32).unwrap();
            let mut uploads = canvas.uploads().unwrap();
            for surface in &state.surfaces {
                let size = Rect::new(0, 0, surface.image.w, surface.image.h);
                uploads
                    .linear_texture(
                        surface.id,
                        size.w as u32,
                        size.h as u32,
                        surface.image.alpha,
                    )
                    .unwrap();
                let pixels = (0..size.w * size.h)
                    .flat_map(|i| [(i % 165) as u8, (i / 9 % 165) as u8, 177, 180])
                    .collect::<Vec<_>>();
                uploads
                    .write(surface.id, scene::area(size), &pixels, &[])
                    .unwrap();
            }
            let (backdrops, _) =
                effects::prepare(&state, &mut uploads, &mut Default::default()).unwrap();
            if blur != 0 {
                let top = &state.surfaces[1];
                let place = Placement::of(top).unwrap();
                assert_eq!(cover(&state, top, &place, damage, &Backdrops::new()), None);
                assert!(cover(&state, top, &place, damage, &backdrops).is_some());
            }

            let mut frame = uploads.paint().unwrap();
            if culled {
                scene::paint_whole(&state, &mut frame, &backdrops, damage).unwrap();
            } else {
                frame
                    .overwrite(
                        scene::area(damage),
                        scene::background(state.desktop_pixel()),
                    )
                    .unwrap();
                for surface in &state.surfaces {
                    scene::draw(&state, &mut frame, surface, damage, Some(&backdrops), true)
                        .unwrap();
                }
            }
            drop(frame.submit().unwrap());
            canvas.completed().unwrap();
            canvas.dump().unwrap()
        };

        assert_eq!(
            render(true),
            render(false),
            "alpha={alpha}, opacity={opacity}, blur={blur}, matte={matte}"
        );
    }
}
