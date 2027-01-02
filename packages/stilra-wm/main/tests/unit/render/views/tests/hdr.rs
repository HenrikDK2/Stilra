//! An HDR monitor beside an SDR one.
use wm_hdr::visibility::HdrState;
pub(crate) mod calibration;
pub(crate) mod interaction;
use super::*;
use stilra_color::Transfer;
use wm::testing::internals::output::output_size::display_replaced;
use wm_color_ops::color_control::{
    panel_color_report, set_brightness, set_night_light, set_reference_white,
};
use wm_color_ops::output_color::{start_sdr, start_with_target};
use wm_commit::color::SurfaceColor;
use wm_core::pixels::Pixels;
use wm_window::outputs::add_outputs;

fn film() -> ColorDescription {
    ColorDescription {
        transfer: Transfer::Pq,
        ..ColorDescription::scrgb()
    }
}

/// [`desktop`] with a small HDR picture on each monitor.
fn cinema() -> Option<Scene> {
    let mut scene = desktop()?;

    for (id, rect) in [
        (7, Rect::new(30, 40, 16, 16)),
        (8, Rect::new(LEFT.0 + 40, 60, 16, 16)),
    ] {
        let index = scene.surface(0, id);
        let surface = &mut scene.state.surfaces[index];
        surface.rect = Some(rect);
        surface.mapped = true;
        surface.decoration.border = false;
        surface.image.w = rect.w;
        surface.image.h = rect.h;
        surface.image.alpha = false;
        surface.order.layer = 2;
        surface.hints.color = Some(Box::new(SurfaceColor::described_for_test(film())));
        paint(surface, id);
        surface.damage.add(Rect::new(0, 0, rect.w, rect.h));
        wm_commit_pixels::hdr_import::import(&mut scene.state, index);
    }

    scene.state.note_hdr_visibility();
    Some(scene)
}

fn start_hdr(state: &mut State) {
    start_with_target(state, plain_settings(), Pixels::Pending);
}

fn paths(state: &State) -> Vec<Option<&'static str>> {
    let films = state.surfaces.iter();
    films
        .filter_map(|surface| surface.image.hdr.as_ref())
        .map(|image| {
            image
                .output_path()
                .map(wm_commit_model::hdr_image::Path::as_str)
        })
        .collect()
}

fn pq(state: &mut State) -> Vec<u8> {
    let gpu = state.render.gpu.as_mut().unwrap();
    gpu.core.canvas.dump_codes().unwrap().expect("HDR codes")
}

#[stilra_unit::test]
fn an_hdr_monitor_and_an_sdr_one_each_show_a_film_their_way() {
    let (Some(mut hdr), Some(mut sdr), Some(mut split)) = (cinema(), cinema(), cinema()) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let ids: Vec<_> = split.state.outputs.iter().map(|output| output.id).collect();
    start_hdr(&mut hdr.state);
    start_sdr(&mut sdr.state, plain_settings());
    let state = &mut split.state;
    state.split_views(&ids);
    state.in_view(ids[1], start_hdr);
    state.in_view(ids[0], |state| start_sdr(state, plain_settings()));

    let expected_sdr = draw(&mut sdr.state).swap_remove(0);
    draw(&mut hdr.state);
    let width = hdr.state.w as usize;
    let area = hdr.state.outputs[1].canvas;
    let expected_pq = crop(&pq(&mut hdr.state), width, area);
    let shown = draw(state);
    let shown_pq = state.draw_view(ids[1], pq).unwrap();

    assert_eq!(paths(state), [None, Some("direct")]);
    assert!(shown[0] == expected_sdr, "the SDR monitor");
    assert!(shown_pq == expected_pq, "the HDR monitor's PQ output");

    // Change only the output encode. Comparing the SDR attachment would miss it.
    state.in_view(ids[1], |state| {
        set_reference_white(state, 280);
    });
    state.dirty.add(area);
    let retuned = draw(state);
    assert!(retuned[0] == shown[0]);
    assert!(state.draw_view(ids[1], pq).unwrap() != shown_pq);

    // One monitor's frame changes nothing for the other's.
    state.dirty.add(state.outputs[0].canvas);
    draw(state);
    assert_eq!(paths(state), [None, Some("direct")]);
    let idle = |state: &mut State, id| state.in_view(id, |state| state.dirty.is_empty());
    assert!(idle(state, ids[1]));
}

#[stilra_unit::test]
fn programs_learn_the_colours_of_their_monitor() {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    add_outputs(state, 1);
    display_replaced(state, 1, LEFT, 60_000);
    let ids: Vec<_> = state.outputs.iter().map(|output| output.id).collect();
    let color = |state: &State, id| {
        state
            .views
            .color_of(Some(id), state.render.output_color.as_deref())
    };
    assert_eq!(color(state, ids[0]), None);

    state.split_views(&ids);
    state.in_view(ids[1], start_hdr);
    let hdr = color(state, ids[1]).unwrap();
    assert_ne!(hdr, ColorDescription::default());
    assert_eq!(color(state, ids[0]), Some(ColorDescription::default()));

    // The same during any monitor's turn.
    for turn in &ids {
        state.in_view(*turn, |state| {
            assert_eq!(color(state, ids[1]), Some(hdr));
            assert_eq!(color(state, ids[0]), Some(ColorDescription::default()));
            assert!(state.views.any_hdr(state.render.output_color.is_some()));
        });
    }

    // The monitor that is left speaks for the whole desktop again.
    state.drop_view(ids[0]);
    assert_eq!(color(state, ids[1]), None);
    assert_eq!(
        state.render.output_color.as_ref().map(|c| c.description),
        Some(hdr)
    );
}

#[stilra_unit::test]
fn global_panel_controls_use_primary_color_during_either_views_turn() {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    add_outputs(state, 1);
    let ids = [state.outputs[0].id, state.outputs[1].id];
    state.split_views(&ids);
    state.in_view(ids[0], |state| {
        let mut settings = plain_settings();
        settings.tuning.brightness = 75;
        start_sdr(state, settings);
    });
    state.in_view(ids[1], start_hdr);

    let report = |state: &State| {
        let report = panel_color_report(state);
        (report.brightness, report.kelvin)
    };
    for output in ids.into_iter().chain(ids.into_iter().rev()) {
        assert_eq!(state.in_view(output, |state| report(state)), (75, 0));
    }

    set_night_light(state, true, 3200);
    set_brightness(state, 60);
    for output in ids.into_iter().rev() {
        assert_eq!(state.in_view(output, |state| report(state)), (60, 3200));
    }
}
