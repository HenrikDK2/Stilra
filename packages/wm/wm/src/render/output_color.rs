use super::{
    hdr_icc::{self, HdrIcc},
    output_icc::load_profile,
};

use crate::{backend::kms::Pixels, state::State, trace::Event};
use stilra_color::{ColorDescription, Options, Primaries, SdrPqRows, Transform};
use stilra_display::WhiteSource;
use wm_core::config::ColorTuning;

use super::hdr_white::description;
pub(crate) use super::hdr_white::{Monitor, Settings, fixture_edid};
pub(crate) use super::output_kernel::gamut_text;
use super::output_kernel::{kernel, sdr_transform};
pub(super) use super::output_kernel::{options, try_kernel};

pub(crate) struct OutputColor {
    pub(crate) description: ColorDescription,
    pub(crate) tuning: ColorTuning,
    /// Night light color temperature in kelvin; `None` is neutral.
    pub(super) temperature: Option<f32>,
    /// Measured display primaries from the ICC profile.
    pub(super) display: Option<Primaries>,
    pub(super) icc: Option<HdrIcc>,
    pub(crate) frame_average: Option<f64>,
    pub(crate) edid_primaries: Option<stilra_display::Primaries>,
    /// Panel gamut SDR content takes, or why the sRGB path is in force.
    pub(crate) native: Result<[[f32; 2]; 4], &'static str>,
    pub(crate) white_source: WhiteSource,
    pub(super) rows: SdrPqRows,
    pub(super) scratch: Vec<u32>,
    pub(crate) pixels: Pixels,
}

pub(crate) fn start_with_target(s: &mut State, settings: Settings, pixels: Pixels) {
    s.color_control.set_base(&settings);

    let description = description(&settings);
    let night = settings.tuning.night.clone();
    let profile = load_profile(&settings.tuning);
    let display = profile.as_ref().map(stilra_color::IccProfile::primaries);
    let white = description.luminance.reference_white as u16;
    let tuning = settings.tuning.clone();
    let source = settings.resolved_white().1;
    let mut native = settings.native_gamut();
    // An unchanged night config skips `night_configure`: keep the shown tint.
    let temperature = s.night_temperature();
    let rows = kernel(
        white,
        options(&settings.tuning, temperature, display, native.ok()),
        &mut native,
    );
    s.output_color = Some(Box::new(OutputColor {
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
        scratch: vec![0; s.w as usize],
        pixels,
    }));
    super::sdr_output::configure(s, &tuning);
    crate::gpu::dmabuf::restore_color_pixels(s);
    s.set_output_color(description);
    stilra_log::info!(
        "hdr",
        "SDR reference white {white} nits (source {}), peak {} nits, gamut {}",
        source.as_str(),
        description.luminance.max,
        gamut_text(&native)
    );
    s.trace.push(Event::OutputColor(white, source.as_str()));
    s.refresh_indicator_colors();
    s.dirty.add(s.bounds());
    s.night_configure(night);
}

/// Config reload: the config becomes the base again and drops panel overrides.
pub(crate) fn reload(state: &mut State, mut settings: Settings) {
    if let Some(output) = &state.output_color {
        settings.frame_average = output.frame_average.or(settings.frame_average);
        settings.edid_primaries = output.edid_primaries.or(settings.edid_primaries);
    }

    state.color_control.clear_white();
    state.color_control.set_base(&settings);
    apply(state, settings);
    state.send_color_state();
}

/// Starts the SDR path: no PQ output, tuning goes to the SDR stage.
pub(crate) fn start_sdr(state: &mut State, settings: Settings) {
    state.color_control.set_base(&settings);
    apply(state, settings);
}

/// Applies `settings` to the running output.
pub(super) fn apply(s: &mut State, settings: Settings) {
    let mut description = description(&settings);
    let night = settings.tuning.night.clone();
    let tuning = settings.tuning.clone();
    let profile = s
        .output_color
        .is_some()
        .then(|| load_profile(&settings.tuning))
        .flatten();
    let display = profile.as_ref().map(stilra_color::IccProfile::primaries);

    if let Some(output) = &s.output_color
        && matches!(output.pixels, Pixels::Pending(_))
    {
        description.luminance.max = output.description.luminance.max;
        description.luminance.min = output.description.luminance.min;
    }

    let white = description.luminance.reference_white as u16;
    let mut native = settings.native_gamut();

    if let Some(output) = &mut s.output_color
        && (output.description != description
            || output.tuning != settings.tuning
            || output.native != native
            || output.display != display
            || output.icc.as_ref().map(HdrIcc::profile) != profile.as_ref().filter(|p| p.has_lut()))
    {
        let described = output.description != description;
        let source = settings.resolved_white().1.as_str();

        output.rows = kernel(
            white,
            options(&settings.tuning, output.temperature, display, native.ok()),
            &mut native,
        );
        output.display = display;
        output.native = native;
        output.icc = profile.and_then(|profile| HdrIcc::new(profile, description.luminance.max));
        output.description = description;
        output.frame_average = settings.frame_average;
        output.edid_primaries = settings.edid_primaries;
        output.white_source = settings.resolved_white().1;
        output.tuning = settings.tuning;
        s.refresh_indicator_colors();
        s.dirty.add(s.bounds());

        if described {
            s.set_output_color(description);
            s.trace.push(Event::OutputColor(white, source));
        }
    }

    super::sdr_output::configure(s, &tuning);
    s.night_configure(night);
}

/// Applies the night light color temperature and repaints the output.
pub(crate) fn set_temperature(state: &mut State, kelvin: Option<f32>) {
    if state.output_color.is_none() || state.mixed_hdr() {
        super::sdr_output::set_temperature(state, kelvin);
    }

    let Some(output) = &mut state.output_color else {
        return;
    };

    output.temperature = kelvin;
    output.rows = kernel(
        output.description.luminance.reference_white as u16,
        options(&output.tuning, kelvin, output.display, output.native.ok()),
        &mut output.native,
    );
    state.refresh_indicator_colors();
    state.dirty.add(state.bounds());
}

impl OutputColor {
    pub(crate) fn needs_icc_pass(&self) -> bool {
        self.icc.is_some()
    }

    pub(crate) fn icc_grid(&self) -> Option<&std::sync::Arc<stilra_color::IccGrid>> {
        self.icc.as_ref().map(|icc| icc.correction.grid())
    }

    pub(crate) fn icc_peak(&self) -> f32 {
        self.description.luminance.max.clamp(1., 10_000.)
    }

    pub(crate) fn resize_memory(&mut self, width: i32, height: i32) {
        if let Pixels::Memory(words) = &mut self.pixels {
            std::sync::Arc::make_mut(words).resize(width as usize * height as usize, 0);
            self.scratch.resize(width as usize, 0);
        }
    }

    /// Conversion preferences of the running output, for HDR surface rows.
    pub(crate) fn options(&self) -> Options {
        options(
            &self.tuning,
            self.temperature,
            self.display,
            self.native.ok(),
        )
    }

    /// Conversion of the composed SDR frame, as the output rows apply it.
    pub(crate) fn frame_transform(&self) -> Transform {
        let white = self.description.luminance.reference_white as u16;

        sdr_transform(white, self.options())
    }

    /// Conversion of an HDR surface image drawn in output space. `copy` images
    /// already hold output signals and take no tuning.
    pub(crate) fn surface_transform(&self, source: &ColorDescription, copy: bool) -> Transform {
        if copy {
            Transform::new(&self.description, &self.description, Options::default())
        } else {
            Transform::from_surface(source, &self.description, self.options())
        }
    }

    pub(crate) fn cursor_white(&self) -> u32 {
        let mut white = [0];
        self.rows.xrgb2101010(&[0x00ff_ffff], &mut white);

        white[0]
    }

    /// Encodes XRGB8888 `input` into output codes exactly as frame pixels are,
    /// so a cursor drawn in output space matches SDR mode.
    pub(crate) fn encode(&self, input: &[u32], output: &mut [u32]) {
        self.rows.xrgb2101010(input, output);
    }

    /// Converts `len` frame pixels starting at output column `x` of row `y`.
    fn span(&mut self, frame: &[u8], start: usize, len: usize, (x, y): (usize, usize)) {
        let input = &mut self.scratch[..len];

        for (word, bytes) in input
            .iter_mut()
            .zip(frame[start * 4..(start + len) * 4].as_chunks::<4>().0)
        {
            *word = u32::from_le_bytes(*bytes);
        }

        self.rows
            .xrgb2101010_at(input, &mut self.pixels[start..start + len], x, y);
    }
}

pub(crate) fn convert(s: &mut State) {
    if let Some(output) = &mut s.output_color {
        let width = s.w as usize;

        if output.scratch.len() > width
            && !(s.hdr_active
                && s.surfaces.iter().any(|w| {
                    w.rect.is_some() && w.hdr.as_ref().is_some_and(|h| h.path.get() == Some("over"))
                }))
        {
            output.scratch.truncate(width);
            output.scratch.shrink_to_fit();
        }

        if let Pixels::Pending(damage) = &mut output.pixels {
            for r in s.dirty.iter() {
                damage.add(r);
            }

            return;
        }
    }

    let mixed = s.mixed_hdr();

    if mixed {
        super::sdr_output::convert(s);
    }

    if s.hdr_active && super::hdr_surface::covers_output(s) {
        super::hdr_surface::paint(s);
        hdr_icc::convert(s);
        return;
    }

    let Some(output) = &mut s.output_color else {
        super::sdr_output::convert(s);

        return;
    };

    let mut pixels = 0;

    let bounds = wm_core::layout::Rect::new(0, 0, s.w, s.h);
    let clips = s
        .outputs
        .iter()
        .filter(|output| output.hdr)
        .map(|output| output.canvas);
    let areas = mixed
        .then_some(clips)
        .into_iter()
        .flatten()
        .chain((!mixed).then_some(bounds));

    for r in areas
        .flat_map(|area| s.dirty.iter().map(move |rect| rect.clip(area)))
        .filter(|rect| rect.w > 0 && rect.h > 0)
    {
        if let Some(words) = output.pixels.packed_mut()
            && super::parallel::convert(
                s.pixel_pool.as_ref(),
                &output.rows,
                &s.frame,
                words,
                s.w as usize,
                r,
            )
        {
            pixels += r.w as u64 * r.h as u64;
            continue;
        }

        for y in r.y..r.y + r.h {
            output.span(
                &s.frame,
                y as usize * s.w as usize + r.x as usize,
                r.w as usize,
                (r.x as usize, y as usize),
            );
            pixels += r.w as u64;
        }
    }

    super::hdr_surface::paint(s);
    hdr_icc::convert(s);

    if pixels > 0 {
        s.trace.push(Event::Number("output-color-pixels", pixels));
    }
}
