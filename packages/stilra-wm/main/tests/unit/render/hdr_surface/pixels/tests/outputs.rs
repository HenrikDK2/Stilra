use super::*;
use wm_render::views::ViewsState as _;
use wm_window::outputs::add_outputs;
use wm_window::surface_outputs::SurfaceOutputsState as _;

#[stilra_unit::test]
fn mixed_hdr_shadow_white_follows_surface_output() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let default_white = ColorDescription::default().luminance.reference_white;
    assert_eq!(shadow_white(&state, &state.surfaces[1]), default_white);

    add_outputs(&mut state, 1);
    state.hdr.per_output = Some(true);
    state.outputs[0].hdr = true;
    state.outputs[0].canvas = Rect::new(0, 0, 1920, 1080);
    state.outputs[1].hdr = false;
    state.outputs[1].canvas = Rect::new(1920, 0, 1920, 1080);
    let hdr_id = state.outputs[0].id;
    let sdr_id = state.outputs[1].id;

    let settings = Settings {
        white: Some(604),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    start_with_target(&mut state, settings, Pixels::Pending);
    assert!(state.mixed_hdr());

    let surface = &mut state.surfaces[1];
    surface.image.w = 100;
    surface.image.h = 100;
    surface.decoration.border = false;

    // On HDR output -> 604 nits.
    surface.rect = Some(Rect::new(10, 10, 100, 100));
    surface.visual = None;
    assert_eq!(shadow_white(&state, &state.surfaces[1]), 604.);

    // On SDR output -> 203 nits.
    state.surfaces[1].rect = Some(Rect::new(2000, 10, 100, 100));
    assert_eq!(shadow_white(&state, &state.surfaces[1]), default_white);

    // Off-workspace capture clears `surface.output` in `sync_surface_outputs` and falls back to `last_output`.
    state.surfaces[1].mapped = true;
    state.surfaces[1].rect = Some(Rect::new(10, 10, 100, 100));
    state.sync_surface_outputs(wm_dispatch_base::output_globals::output_id);
    assert_eq!(state.surfaces[1].output, Some(hdr_id));
    assert_eq!(state.surfaces[1].last_output, Some(hdr_id));
    state.surfaces[1].rect = None;
    state.sync_surface_outputs(wm_dispatch_base::output_globals::output_id);
    assert_eq!(state.surfaces[1].output, None);
    assert_eq!(state.surfaces[1].last_output, Some(hdr_id));
    assert_eq!(shadow_white(&state, &state.surfaces[1]), 604.);

    state.surfaces[1].rect = Some(Rect::new(2000, 10, 100, 100));
    state.sync_surface_outputs(wm_dispatch_base::output_globals::output_id);
    state.surfaces[1].rect = None;
    state.sync_surface_outputs(wm_dispatch_base::output_globals::output_id);
    assert_eq!(state.surfaces[1].output, None);
    assert_eq!(state.surfaces[1].last_output, Some(sdr_id));
    assert_eq!(shadow_white(&state, &state.surfaces[1]), default_white);

    // Hostile non-positive / NaN white values clamp cleanly.
    assert_eq!(sdr_description(0.).luminance.reference_white, 1.);
    assert_eq!(sdr_description(-10.).luminance.reference_white, 1.);
    assert_eq!(
        sdr_description(f32::NAN).luminance.reference_white,
        default_white
    );
}

#[stilra_unit::test]
fn multi_monitor_views_shadow_white_follows_owning_monitor_across_views() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let default_white = ColorDescription::default().luminance.reference_white;
    add_outputs(&mut state, 1);
    state.outputs[0].canvas = Rect::new(0, 0, 1920, 1080);
    state.outputs[1].canvas = Rect::new(1920, 0, 1920, 1080);
    let ids = [state.outputs[0].id, state.outputs[1].id];
    state.split_views(&ids);
    assert!(state.views.several());

    let hdr_settings = |white| Settings {
        white: Some(white),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    state.in_view(ids[0], |state| {
        start_with_target(state, hdr_settings(604), Pixels::Pending);
    });

    for (index, rect) in [
        (0, Rect::new(10, 10, 100, 100)),
        (1, Rect::new(2000, 10, 100, 100)),
    ] {
        let surface = &mut state.surfaces[index];
        surface.mapped = true;
        surface.rect = Some(rect);
        surface.image.w = 100;
        surface.image.h = 100;
        surface.decoration.border = false;
    }

    state.sync_surface_outputs(wm_dispatch_base::output_globals::output_id);

    // Monitor 0 is HDR (604 nits) and monitor 1 is SDR (203 nits), regardless of entered view.
    for turn in [None, Some(ids[0]), Some(ids[1])] {
        let check = |state: &State| {
            assert_eq!(shadow_white(state, &state.surfaces[0]), 604.);
            assert_eq!(shadow_white(state, &state.surfaces[1]), default_white);
        };
        match turn {
            Some(id) => state.in_view(id, |state| check(state)),
            None => check(&state),
        }
    }

    // Two heterogeneous HDR monitors (604 nits + 320 nits) plus off-workspace `last_output`.
    state.in_view(ids[1], |state| {
        start_with_target(state, hdr_settings(320), Pixels::Pending);
    });
    state.surfaces[1].rect = None;
    state.sync_surface_outputs(wm_dispatch_base::output_globals::output_id);
    assert_eq!(state.surfaces[1].output, None);
    assert_eq!(state.surfaces[1].last_output, Some(ids[1]));

    for id in ids {
        state.in_view(id, |state| {
            assert_eq!(shadow_white(state, &state.surfaces[0]), 604.);
            assert_eq!(shadow_white(state, &state.surfaces[1]), 320.);
        });
    }
}
