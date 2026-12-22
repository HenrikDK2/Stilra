//! A live panel can see the wallpaper and another client through a clipped blur layer.
use super::*;
use stilra_sys_vulkan::vk::sim_counters;

fn paint(state: &State, canvas: &mut Canvas, texture_alpha: bool, source: Rect) -> (Vec<u8>, bool) {
    let mut uploads = canvas.uploads().unwrap();
    let wall = &state.surfaces[0];
    let size = Rect::new(0, 0, wall.image.w, wall.image.h);
    uploads
        .texture(wall.id, size.w as u32, size.h as u32, texture_alpha)
        .unwrap();
    let alpha = if texture_alpha { 128 } else { 255 };
    let pixels = [17, 93, 72, alpha].repeat((size.w * size.h) as usize);
    uploads
        .write(wall.id, scene::area(size), &pixels, &[])
        .unwrap();
    let mut frame = uploads.paint();
    frame
        .overwrite(scene::area(state.bounds()), [1., 0., 1., 1.])
        .unwrap();
    // Process-wide counters are diagnostic only. Run this test in isolation.
    let report = std::env::var_os("STILRA_PIXEL_DIR").is_some();
    if report {
        sim_counters::take();
    }
    let filled = scene::paint_below(
        state,
        &mut frame,
        &state.surfaces[2],
        source,
        &Default::default(),
    )
    .unwrap();
    if report {
        let work = sim_counters::take();
        eprintln!(
            "backdrop fill={filled} draws={} pixels={}",
            work.draws, work.shaded_px
        );
    }
    drop(frame.submit().unwrap());
    canvas.completed().unwrap();
    (canvas.dump().unwrap(), filled)
}

#[stilra_unit::test]
fn wallpaper_replaces_only_a_fully_covered_backdrop_fill() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    with_scene(2, |state| {
        resize(state, 96);
        let mut canvas = Canvas::new(graphics, 96, 96).unwrap();
        let client = &mut state.surfaces[1];
        client.material.effects.blur = 0;
        client.rect = Some(Rect::new(25, 30, 20, 20));
        client.image.w = 20;
        client.image.h = 20;
        client.image.solid_pixel = Some([19, 20, 26, 128]);
        let clip = Rect::new(7, 11, 80, 60);
        let (reference, filled) = paint(state, &mut canvas, false, clip);
        assert!(filled);
        state.surfaces[0].layer_shell.namespace = "wallpaper".into();
        let (candidate, filled) = paint(state, &mut canvas, false, clip);
        // opt-switch: owner=gpu since=2026-12-20
        assert_eq!(filled, !stilra_sys::opt!("vk-backdrop-fill"));
        assert!(reference == candidate);
        assert_eq!(&candidate[..4], &[255, 0, 255, 255]);
        let pixel = |x: usize, y: usize| &candidate[(96 * y + x) * 4..][..4];
        assert_eq!(pixel(7, 11), [17, 93, 72, 255]);
        assert_ne!(pixel(25, 30), pixel(7, 11));

        // A one-pixel gap at the clipped right edge must still show the desktop.
        state.surfaces[0].image.w = 86;
        let (gap, filled) = paint(state, &mut canvas, false, clip);
        assert!(filled);
        assert_eq!(&gap[(96 * 11 + 86) * 4..][..3], &state.desktop_pixel()[..3]);
        state.surfaces[0].image.w = 96;
        assert!(paint(state, &mut canvas, true, clip).1, "alpha texture");
        state.surfaces[0].material.effects.opacity = 99;
        assert!(paint(state, &mut canvas, false, clip).1, "fading wallpaper");
        state.surfaces[0].material.effects.opacity = 100;
        state.surfaces[0].hints.color = Some(Box::new(
            crate::handlers::color_management::SurfaceColor::described_for_test(
                stilra_color::ColorDescription::scrgb(),
            ),
        ));
        crate::render::hdr_surface::import(state, 0);
        assert!(state.surfaces[0].image.hdr.is_some());
        assert!(paint(state, &mut canvas, false, clip).1, "HDR source");
    });
}
