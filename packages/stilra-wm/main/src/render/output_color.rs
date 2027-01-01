use super::hdr_icc::HdrIcc;
use super::output_icc::load_profile;
use crate::capture::indicator::ShareIndicator as _;
use crate::handlers::desktop::panel::color::PanelColorState as _;
use crate::handlers::surface::color_management::ColorState as _;
use crate::output::output_scale::mixed_hdr;
#[cfg(feature = "unit-tests")]
use crate::render::color_control::set_reference_white;
use crate::render::night_light::night_configure;
use crate::render::night_light::night_temperature;
use crate::render::views::ViewsState as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::access::AccessState as _;

use crate::state::State;
use crate::trace::Event;
use wm_core::pixels::Pixels;

pub(crate) use super::hdr_white::Monitor;
pub(crate) use super::hdr_white::Settings;
use super::hdr_white::description;
pub(crate) use super::hdr_white::fixture_edid;
pub(crate) use super::output_kernel::SceneColor;
pub(crate) use super::output_kernel::gamut_text;
use super::output_kernel::kernel;
pub(super) use super::output_kernel::options;
pub(super) use super::output_kernel::try_kernel;
pub(crate) use wm_view_model::output_color::OutputColor;

/// The config settings of a monitor that starts. The overrides end, unless they belong to
/// the monitors that already run.
fn starting(state: &mut State, settings: Settings, hdr: bool) -> Settings {
    let control = &mut state.render.color_control;
    control.set_base(&settings);

    if !state.views.several() {
        control.drop_overrides();
    }

    control.overriding(settings, hdr)
}

pub(crate) fn start_with_target(state: &mut State, settings: Settings, pixels: Pixels) {
    let settings = starting(state, settings, true);

    let description = description(&settings);
    let night = settings.tuning.night.clone();
    let profile = load_profile(&settings.tuning);
    let display = profile.as_ref().map(stilra_color::IccProfile::primaries);
    let white = description.luminance.reference_white as u16;
    let tuning = settings.tuning.clone();
    let source = settings.resolved_white().1;
    let mut native = settings.native_gamut();
    // An unchanged night config skips `night_configure`: keep the shown tint.
    let temperature = night_temperature(state);
    let rows = kernel(
        white,
        options(&settings.tuning, temperature, display, native.ok()),
        &mut native,
    );
    state.render.output_color = Some(Box::new(OutputColor {
        description,
        rows,
        frame_average: settings.frame_average,
        edid_primaries: settings.edid_primaries,
        native,
        white_source: source,
        display,
        icc: profile.and_then(|profile| HdrIcc::new(profile, description.luminance.max)),
        temperature,
        tuning: settings.tuning,
        scratch: vec![0; state.w as usize],
        pixels,
    }));
    super::sdr_output::configure(state, &tuning);
    crate::gpu::dmabuf::restore_color_pixels(state);
    state.set_output_color(description);
    stilra_log::info!(
        "hdr",
        "SDR reference white {white} nits (source {}), peak {} nits, gamut {}",
        source.as_str(),
        description.luminance.max,
        gamut_text(&native)
    );
    state.trace.push(Event::OutputColor(white, source.as_str()));
    super::hdr_surface::invalidate_shadows(state);
    state.refresh_indicator_colors();
    state.capture.invalidate_frame();
    state.dirty.add(state.bounds());
    night_configure(state, night);
}

/// Ends the HDR output stage and invalidates cached HDR shadows.
pub(crate) fn stop(state: &mut State) -> Option<Box<OutputColor>> {
    let previous = state.render.output_color.take()?;
    state.capture.invalidate_frame();
    super::hdr_surface::invalidate_shadows(state);
    Some(previous)
}

/// Config reload: the config becomes the base again and drops panel overrides. `settings`
/// gives those of a monitor from the ones it runs with.
pub(crate) fn reload(state: &mut State, settings: impl Fn(Option<&Settings>) -> Settings) {
    state.render.color_control.drop_overrides();
    state.every_view(|state| {
        let settings = settings(state.render.color_control.base());
        reload_monitor(state, settings);
    });
    state.send_color_state();
}

fn reload_monitor(state: &mut State, mut settings: Settings) {
    if let Some(output) = &state.render.output_color {
        settings.frame_average = output.frame_average.or(settings.frame_average);
        settings.edid_primaries = output.edid_primaries.or(settings.edid_primaries);
    }

    state.render.color_control.clear_white();
    state.render.color_control.set_base(&settings);
    apply(state, settings, false);
}

/// Starts the SDR path: no PQ output, tuning goes to the SDR stage.
pub(crate) fn start_sdr(state: &mut State, settings: Settings) {
    let settings = starting(state, settings, false);
    apply(state, settings, false);
}

/// Applies `settings` to the running output.
pub(super) fn apply(state: &mut State, settings: Settings, runtime: bool) {
    let mut description = description(&settings);
    let night = settings.tuning.night.clone();
    let tuning = settings.tuning.clone();
    if let Some(output) = &state.render.output_color
        && matches!(output.pixels, Pixels::Pending)
    {
        description.luminance.max = output.description.luminance.max;
        description.luminance.min = output.description.luminance.min;
    }

    // The grid depends on the profile and peak, not reference white. Keep
    // the validated result (including a rejected profile) until a reload or
    // target change. The mixed-output SDR stage has no HDR white input.
    let reuse = runtime
        && state.render.output_color.as_ref().is_some_and(|output| {
            output.tuning == tuning
                && output.description.luminance.max.to_bits() == description.luminance.max.to_bits()
                && output.edid_primaries == settings.edid_primaries
                && output.frame_average == settings.frame_average
        });
    let profile = if !reuse && state.render.output_color.is_some() {
        load_profile(&tuning)
    } else {
        None
    };
    let display = if reuse {
        state
            .render
            .output_color
            .as_ref()
            .and_then(|out| out.display)
    } else {
        profile.as_ref().map(stilra_color::IccProfile::primaries)
    };

    let white = description.luminance.reference_white as u16;
    let source = settings.resolved_white().1;
    let mut native = settings.native_gamut();

    if let Some(output) = &mut state.render.output_color {
        output.white_source = source;
    }

    if let Some(output) = &mut state.render.output_color
        && (output.description != description
            || output.tuning != settings.tuning
            || output.native != native
            || output.display != display
            || (!reuse
                && output.icc.as_ref().map(HdrIcc::profile)
                    != profile.as_ref().filter(|p| p.has_lut())))
    {
        let described = output.description != description;
        let white_changed = output.description.luminance.reference_white.to_bits()
            != description.luminance.reference_white.to_bits();
        output.rows = kernel(
            white,
            options(&settings.tuning, output.temperature, display, native.ok()),
            &mut native,
        );
        output.display = display;
        output.native = native;
        if !reuse {
            output.icc =
                profile.and_then(|profile| HdrIcc::new(profile, description.luminance.max));
        }
        output.description = description;
        output.frame_average = settings.frame_average;
        output.edid_primaries = settings.edid_primaries;
        output.tuning = settings.tuning;
        state.refresh_indicator_colors();
        state.capture.invalidate_frame();
        state.dirty.add(state.bounds());

        if white_changed {
            super::hdr_surface::invalidate_shadows(state);
        }

        if described {
            state.set_output_color(description);
            state.trace.push(Event::OutputColor(white, source.as_str()));
        }
    }

    if !reuse {
        super::sdr_output::configure(state, &tuning);
    }

    night_configure(state, night);
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn reload_at_the_same_white_reports_saved_white_without_damage() {
    use stilra_display::WhiteSource;

    let mut scene = crate::testing::scene::Scene::new(1);
    let state = &mut scene.state;
    let mut settings = Settings {
        white: None,
        frame_average: None,
        peak: None,
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    start_with_target(state, settings.clone(), Pixels::Pending);
    set_reference_white(state, 250);
    state.dirty.clear();
    assert_eq!(
        state.render.output_color.as_ref().unwrap().white_source,
        WhiteSource::Config
    );

    settings.monitor.state.white = Some(250);
    reload(state, |_| settings.clone());
    let color = state.render.output_color.as_ref().unwrap();
    assert_eq!(color.description.luminance.reference_white, 250.);
    assert_eq!(color.white_source, WhiteSource::State);
    assert_eq!(state.render.color_control.white(), None);
    assert!(state.dirty.is_empty());
}

/// Applies the night light color temperature and repaints the output.
pub(crate) fn set_temperature(state: &mut State, kelvin: Option<f32>) {
    if state.render.output_color.is_none() || mixed_hdr(state) {
        super::sdr_output::set_temperature(state, kelvin);
    }

    let Some(output) = &mut state.render.output_color else {
        return;
    };

    output.temperature = kelvin;
    output.rows = kernel(
        output.description.luminance.reference_white as u16,
        options(&output.tuning, kelvin, output.display, output.native.ok()),
        &mut output.native,
    );
    state.refresh_indicator_colors();
    state.capture.invalidate_frame();
    state.dirty.add(state.drawn_area());
}
