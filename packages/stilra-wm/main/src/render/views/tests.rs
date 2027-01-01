//! Monitors drawn one at a time show the pixels one frame of the whole desktop has.
use super::*;
use crate::{
    output::{output_scale::mixed_hdr, output_size::display_replaced, outputs::add_outputs},
    render::color_control::{keeping_colors, set_brightness, set_night_light, set_reference_white},
    render::gpu::{dumb::GpuDumbState, propagation::PropagationStateOps as _},
    state::Surface,
    testing::scene::Scene,
};

mod capture;
mod fullscreen;
mod hdr;
mod locked;
mod overlays;
mod overview;

const LEFT: (i32, i32) = (96, 64);
/// Of another size than the left one, as monitors are.
const RIGHT: (i32, i32) = (64, 80);

/// A wallpaper, a translucent window with a blurred backdrop across both monitors and an
/// opaque one. `None` without a Vulkan device.
fn desktop() -> Option<Scene> {
    desktop_of(LEFT, RIGHT)
}

/// The same scene on monitors of the sizes `left` and `right`.
fn desktop_of(left: (i32, i32), right: (i32, i32)) -> Option<Scene> {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    add_outputs(state, 1);
    state.outputs[1].set_native_size(right);
    display_replaced(state, 1, left, 60_000);
    let size = (state.w, state.h);
    state.render.gpu = Some(crate::gpu::test_vulkan::renderer(size)?);
    state.render.effects_enabled = true;

    let whole = state.bounds();
    let across = Rect::new(left.0 - 30, 10, 60, 40);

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
    draw_with(state, false)
}

/// Like [`draw`]; `pointer`: with the pointer image, as without a cursor plane.
fn draw_with(state: &mut State, pointer: bool) -> Vec<Vec<u8>> {
    let outputs: Vec<_> = state.outputs.iter().map(|o| (o.id, o.canvas)).collect();

    if !state.views.several() {
        state.gpu_compose_dumb(pointer).unwrap();
        let desktop = dump(state);
        let width = state.w as usize;

        return outputs
            .iter()
            .map(|(_, area)| crop(&desktop, width, *area))
            .collect();
    }

    state.deal_damage(State::spread_damage);
    outputs
        .iter()
        .map(|(id, _)| {
            state
                .draw_view(*id, |state| {
                    if !state.dirty.is_empty() {
                        state.gpu_compose_dumb(pointer).unwrap();
                    }

                    dump(state)
                })
                .unwrap()
        })
        .collect()
}

/// Ids of the monitors that still have something to draw.
fn waiting(state: &mut State) -> Vec<u32> {
    state.deal_damage(State::spread_damage);
    let outputs = state.views.outputs().into_iter();

    outputs
        .filter(|id| state.in_view(*id, |state| !state.dirty.is_empty()))
        .collect()
}

fn dump(state: &mut State) -> Vec<u8> {
    let pure_hdr = state.render.output_color.is_some() && !mixed_hdr(state);
    let gpu = state.render.gpu.as_mut().unwrap();
    if pure_hdr {
        gpu.core.canvas.dump_codes().unwrap().expect("HDR codes")
    } else {
        gpu.core.canvas.dump().unwrap()
    }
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
    add_outputs(state, 1);
    display_replaced(state, 1, LEFT, 60_000);
    let ids: Vec<_> = state.outputs.iter().map(|output| output.id).collect();
    state.split_views(&ids);
    let edge = state.outputs[1].canvas.x;

    for id in &ids {
        state.in_view(*id, |state| state.dirty.clear());
    }

    let clean = |state: &mut State, id| state.in_view(id, |state| state.dirty.is_empty());
    state.dirty.clear();
    state.dirty.add(Rect::new(10, 10, 5, 5));
    state.deal_damage(State::spread_damage);
    assert!(!clean(state, ids[0]));
    assert!(clean(state, ids[1]));

    // Damage found while one monitor is drawn reaches the other with the next frame.
    state.in_view(ids[0], |state| {
        state.dirty.clear();
        state.dirty.add(Rect::new(edge - 5, 0, 10, 10));
        assert_eq!(state.dirty.iter().count(), 1);
    });
    assert!(clean(state, ids[1]));
    state.deal_damage(State::spread_damage);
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
    set_brightness(&mut whole.state, 50);
    set_brightness(&mut split.state, 50);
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
    check(&|state| set_night_light(state, true, 3000), "night light");
    check(&|state| set_brightness(state, 80), "brighter");
    check(&|state| set_night_light(state, false, 0), "night light off");
    check(
        &|state| reload(state, |_| plain_settings()),
        "as configured",
    );
}

#[stilra_unit::test]
fn a_monitor_that_returns_keeps_the_brightness_and_night_light_of_the_panel() {
    use crate::render::output_color::start_sdr;

    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    let start = |state: &mut State| start_sdr(state, plain_settings());
    let shown = |state: &State| {
        let control = &state.render.color_control;
        let report = control.report_monitor(&control.monitor, false);
        (report.brightness, report.kelvin)
    };
    start(state);
    let configured = shown(state);
    set_brightness(state, 40);
    set_night_light(state, true, 3000);
    assert_eq!(shown(state), (40, 3000));

    set_reference_white(state, 180);
    keeping_colors(state, true, start);
    assert_eq!(shown(state), (40, 3000));
    assert_eq!(state.render.color_control.white(), Some(180));

    // Another monitor was plugged in: its white is its own.
    keeping_colors(state, false, start);
    assert_eq!(shown(state), (40, 3000));
    assert_eq!(state.render.color_control.white(), None);

    // Coming back from another console starts from the config.
    start(state);
    assert_eq!(shown(state), configured);
}

/// Between the look that finds a second monitor and its first frame.
#[stilra_unit::test]
fn the_first_monitor_draws_its_part_while_another_one_is_coming() {
    let (Some(mut whole), Some(mut split)) = (desktop(), desktop()) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let state = &mut split.state;
    let first = state.outputs[0].id;
    state.split_views(&[first]);
    let expected = draw(&mut whole.state);
    state.deal_damage(State::spread_damage);
    let shown = |state: &mut State| {
        let image = state.draw_view(first, |state| {
            state.gpu_compose_dumb(false).unwrap();
            dump(state)
        });
        image.unwrap()
    };
    assert!(shown(state) == expected[0]);

    // The other one never came on.
    state.join_views();
    assert!(!state.views.several());
    assert!(!state.dirty.is_empty(), "all of it is drawn again");
}
