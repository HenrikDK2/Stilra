//! Monitors drawn one at a time show the pixels one frame of the whole desktop has.
use super::*;
use crate::state::Surface;
use crate::testing::scene::Scene;

const LEFT: (i32, i32) = (96, 64);
/// Of another size than the left one, as monitors are.
const RIGHT: (i32, i32) = (64, 80);

/// A wallpaper, a translucent window with a blurred backdrop across both monitors and an
/// opaque one. `None` without a Vulkan device.
fn desktop() -> Option<Scene> {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    state.add_outputs(1);
    state.outputs[1].set_native_size(RIGHT);
    state.display_replaced(LEFT, 60_000);
    let size = (state.w, state.h);
    let renderer = crate::gpu::Selection::Vulkan.open("headless", size).ok()?;
    state.render.gpu = Some(crate::gpu::Renderer::new(renderer));
    state.render.effects_enabled = true;

    let whole = state.bounds();
    let across = Rect::new(LEFT.0 - 30, 10, 60, 40);

    for (id, rect, alpha) in [
        (4, whole, false),
        (5, across, true),
        (6, Rect::new(4, 4, 20, 20), false),
    ] {
        let index = scene.surface(0, id);
        let surface = &mut scene.state.surfaces[index];
        surface.rect = Some(rect);
        surface.mapped = true;
        surface.decoration.border = false;
        surface.image.w = rect.w;
        surface.image.h = rect.h;
        surface.image.alpha = alpha;
        surface.order.layer = if id == 4 { -2 } else { 1 };
        paint(surface, id);
    }

    let glass = &mut scene.state.surfaces[1].material.effects;
    glass.blur = 9;
    scene.state.dirty.add(whole);

    Some(scene)
}

fn paint(surface: &mut Surface, seed: u32) {
    let (w, h) = (surface.image.w as u32, surface.image.h as u32);
    let mut pixels = crate::state::PixelStorage::new((w * h * 4) as usize);

    for (at, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at as u32 % w, at as u32 / w);
        let shade = ((x * 5) ^ (y * 3) ^ (seed * 40)) as u8;
        *pixel = if surface.image.alpha {
            [shade / 4, 20, 10, 90]
        } else {
            [shade, shade.wrapping_mul(3), 255 - shade, 255]
        };
    }

    surface.image.pixels = pixels;
}

/// Draws what is damaged and returns the images of the monitors, left to right.
fn draw(state: &mut State) -> Vec<Vec<u8>> {
    let outputs: Vec<_> = state.outputs.iter().map(|o| (o.id, o.canvas)).collect();

    if !state.views.several() {
        state.gpu_compose_dumb(false).unwrap();
        let desktop = dump(state);
        let width = state.w as usize;

        return outputs
            .iter()
            .map(|(_, area)| crop(&desktop, width, *area))
            .collect();
    }

    state.deal_damage();
    outputs
        .iter()
        .map(|(id, _)| {
            state
                .draw_view(*id, |state| {
                    if !state.dirty.is_empty() {
                        state.gpu_compose_dumb(false).unwrap();
                    }

                    dump(state)
                })
                .unwrap()
        })
        .collect()
}

fn dump(state: &mut State) -> Vec<u8> {
    let gpu = state.render.gpu.as_mut().unwrap();
    gpu.core.canvas.dump().unwrap()
}

fn crop(desktop: &[u8], width: usize, area: Rect) -> Vec<u8> {
    (area.y..area.y + area.h)
        .flat_map(|y| {
            let start = (y as usize * width + area.x as usize) * 4;
            desktop[start..start + area.w as usize * 4].to_vec()
        })
        .collect()
}

#[stilra_unit::test]
fn each_monitor_shows_its_part_of_the_desktop() {
    let (Some(mut whole), Some(mut split)) = (desktop(), desktop()) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let ids: Vec<_> = split.state.outputs.iter().map(|output| output.id).collect();
    split.state.split_views(&ids);

    let mut check = |change: &dyn Fn(&mut State), what: &str| {
        change(&mut whole.state);
        change(&mut split.state);
        let expected = draw(&mut whole.state);
        let shown = draw(&mut split.state);

        for (monitor, (shown, expected)) in shown.iter().zip(&expected).enumerate() {
            assert!(shown == expected, "{what}: monitor {monitor}");
        }

        shown
    };

    let first = check(&|_| (), "first frame");
    assert_ne!(first[0][..64], first[1][..64], "the desktop has a pattern");

    let moved = check(
        &|state| {
            let old = state.surfaces[2].rect.unwrap();
            let new = Rect::new(LEFT.0 - 6, 30, 20, 20);
            state.surfaces[2].rect = Some(new);
            state.dirty.add(old);
            state.dirty.add(new);
        },
        "a window moved under the blur and across the edge",
    );
    assert!(moved[0] != first[0] && moved[1] != first[1]);

    check(&|state| state.dirty.add(Rect::new(3, 3, 2, 2)), "one spot");
    check(&|state| state.dirty.add(state.bounds()), "everything");
}

/// A monitor without news has nothing to draw, whatever happens on another.
#[stilra_unit::test]
fn damage_goes_to_the_monitors_that_show_it() {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    state.add_outputs(1);
    state.display_replaced(LEFT, 60_000);
    let ids: Vec<_> = state.outputs.iter().map(|output| output.id).collect();
    state.split_views(&ids);
    let edge = state.outputs[1].canvas.x;

    for id in &ids {
        state.in_view(*id, |state| state.dirty.clear());
    }

    let clean = |state: &mut State, id| state.in_view(id, |state| state.dirty.is_empty());
    state.dirty.clear();
    state.dirty.add(Rect::new(10, 10, 5, 5));
    state.deal_damage();
    assert!(!clean(state, ids[0]));
    assert!(clean(state, ids[1]));

    // Damage found while one monitor is drawn reaches the other with the next frame.
    state.in_view(ids[0], |state| {
        state.dirty.clear();
        state.dirty.add(Rect::new(edge - 5, 0, 10, 10));
        assert_eq!(state.dirty.iter().count(), 1);
    });
    assert!(clean(state, ids[1]));
    state.deal_damage();
    let found = state.in_view(ids[1], |state| state.dirty.iter().collect::<Vec<_>>());
    assert_eq!(found, [Rect::new(edge, 0, 5, 10)]);
}

/// Whichever monitor goes, the one that stays keeps its own images and planes.
#[stilra_unit::test]
fn the_monitor_that_stays_keeps_its_parts() {
    for gone in [0, 1] {
        let Some(mut scene) = desktop() else {
            return eprintln!("skipped: no Vulkan device");
        };
        let state = &mut scene.state;
        let ids: Vec<_> = state.outputs.iter().map(|output| output.id).collect();
        state.split_views(&ids);
        draw(state);

        for id in &ids {
            state.in_view(*id, |state| {
                state.clock.presentation_seq = u64::from(*id) * 100
            });
        }

        let stays = ids[1 - gone];
        state.drop_view(ids[gone]);
        assert!(!state.views.several());
        assert_eq!(state.clock.presentation_seq, u64::from(stays) * 100);

        let canvas = state.outputs[1 - gone].canvas;
        let size = state.render.gpu.as_ref().unwrap().core.canvas.size();
        assert_eq!(size, (canvas.w as u32, canvas.h as u32));
    }
}

/// Whether every pixel is the plain background.
fn blank(state: &State, image: &[u8]) -> bool {
    let background = state.desktop_pixel();

    image
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == background)
}

fn connected(id: u32, size: (i32, i32)) -> crate::output::hotplug::Connected {
    crate::output::hotplug::Connected {
        id,
        name: format!("DP-{id}"),
        description: String::new(),
        size,
        refresh_mhz: 60_000,
    }
}

/// Plugs in a second monitor and returns the images of both after their first frame.
fn plug(state: &mut State) -> Vec<Vec<u8>> {
    state.monitors_connected(&[connected(1, LEFT), connected(2, RIGHT)]);
    state.split_views(&[1, 2]);
    draw(state)
}

/// Not even the first frame of a monitor plugged into a locked session shows the desktop.
#[stilra_unit::test]
fn a_monitor_plugged_in_while_locked_shows_nothing_of_the_desktop() {
    for locked in [false, true] {
        let mut scene = Scene::new(1);
        let state = &mut scene.state;
        state.display_replaced(LEFT, 60_000);
        let size = (state.w, state.h);
        let Ok(renderer) = crate::gpu::Selection::Vulkan.open("headless", size) else {
            return eprintln!("skipped: no Vulkan device");
        };
        state.render.gpu = Some(crate::gpu::Renderer::new(renderer));

        // A window on each of the workspaces the two monitors show.
        for (id, workspace) in [(4, 0), (5, 1)] {
            let index = scene.surface(0, id);
            let surface = &mut scene.state.surfaces[index];
            surface.mapped = true;
            surface.image.w = 48;
            surface.image.h = 48;
            paint(surface, id);
            let window = surface.id;
            scene.state.model.switch(workspace);
            scene.state.model.insert_with_geometry(window, None, None);
        }

        let state = &mut scene.state;
        state.model.switch(0);
        state.arrange();
        state.session.lock.set_locked(locked);
        state.arrange();
        let shown = plug(state);

        for (monitor, image) in shown.iter().enumerate() {
            assert_eq!(blank(state, image), locked, "monitor {monitor}");
        }
    }
}

/// `locked` promises that no monitor shows the desktop any more.
#[stilra_unit::test]
fn a_lock_waits_for_the_locked_frame_of_every_monitor() {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    state.monitors_connected(&[connected(1, LEFT), connected(2, RIGHT)]);
    state.split_views(&[1, 2]);
    let queued = state.clock.seq;
    state.session.lock.set_locked(true);
    let compose = |state: &mut State, output| {
        state.in_view(output, |state| {
            state.prepare_present();
            state.clock.seq += 1;
            state.clock.seq
        })
    };
    let first = compose(state, 1);
    let second = compose(state, 2);

    // The slower monitor still shows its frame from before.
    state.in_view(2, |state| state.lock_frame_shown(queued));
    state.in_view(1, |state| state.lock_frame_shown(first));
    assert!(!state.lock_presented());

    // A later flip of the fast one says nothing about the slow one.
    let later = compose(state, 1);
    assert!(later > second);
    state.in_view(1, |state| state.lock_frame_shown(later));
    assert!(!state.lock_presented());

    state.in_view(2, |state| state.lock_frame_shown(second));
    assert!(state.lock_presented());
}

fn plain_settings() -> crate::render::output_color::Settings {
    crate::render::output_color::Settings {
        white: None,
        frame_average: None,
        peak: None,
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    }
}

/// The panel changes brightness and night light of every monitor, a later one included.
#[stilra_unit::test]
fn every_monitor_follows_brightness_and_night_light() {
    use crate::render::output_color::{reload, start_sdr};

    let (Some(mut whole), Some(mut split)) = (desktop(), desktop()) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let ids: Vec<_> = split.state.outputs.iter().map(|output| output.id).collect();
    start_sdr(&mut whole.state, plain_settings());
    split.state.split_views(&ids);

    // The second monitor starts after the request, as one that is plugged in later.
    split
        .state
        .in_view(ids[0], |state| start_sdr(state, plain_settings()));
    whole.state.set_brightness(50);
    split.state.set_brightness(50);
    split
        .state
        .in_view(ids[1], |state| start_sdr(state, plain_settings()));

    let mut last = Vec::new();
    let mut check = |change: &dyn Fn(&mut State), what: &str| {
        change(&mut whole.state);
        change(&mut split.state);
        let expected = draw(&mut whole.state);
        let shown = draw(&mut split.state);
        assert!(shown == expected, "{what}");

        for (monitor, (now, before)) in shown.iter().zip(&last).enumerate() {
            assert!(now != before, "{what}: monitor {monitor}");
        }

        last = shown;
    };

    check(&|_| (), "half as bright");
    check(&|state| state.set_night_light(true, 3000), "night light");
    check(&|state| state.set_brightness(80), "brighter");
    check(&|state| state.set_night_light(false, 0), "night light off");
    check(
        &|state| reload(state, |_| plain_settings()),
        "as configured",
    );
}
