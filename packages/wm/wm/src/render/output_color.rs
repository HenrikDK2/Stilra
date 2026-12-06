use super::{
    hdr_icc::{self, HdrIcc},
    output_icc::load_profile,
};

use crate::{backend::kms::Pixels, state::State, trace::Event};
use stilra_color::{ColorDescription, Options, Primaries, SdrPqRows, Transfer, Transform};
use wm_core::config::ColorTuning;

pub(crate) struct OutputColor {
    pub(super) description: ColorDescription,
    pub(super) tuning: ColorTuning,
    /// Night light color temperature in kelvin; `None` is neutral.
    pub(super) temperature: Option<f32>,
    /// Measured display primaries from the ICC profile.
    pub(super) display: Option<Primaries>,
    pub(super) icc: Option<HdrIcc>,
    pub(super) rows: SdrPqRows,
    pub(super) scratch: Vec<u32>,
    pub(crate) pixels: Pixels,
}

/// Output settings from the config and the display.
#[derive(Clone)]
pub(crate) struct Settings {
    pub white: Option<u16>,
    pub peak: Option<f64>,
    pub min: Option<f64>,
    pub tuning: ColorTuning,
}

fn kernel(white: u16, options: Options) -> SdrPqRows {
    try_kernel(white, options).expect("SDR fits the BT.2020 PQ output")
}

/// `None` when the options leave the fast SDR path, e.g. a display gamut narrower than sRGB.
pub(super) fn try_kernel(white: u16, options: Options) -> Option<SdrPqRows> {
    sdr_transform(white, options)
        .sdr_pq_rows()
        .map(|rows| rows.with_kernel(stilra_sys::color::sdr))
}

/// SDR frame at reference white `white` to the BT.2020 PQ output signal.
fn sdr_transform(white: u16, options: Options) -> Transform {
    let mut src = ColorDescription::default();
    src.luminance.reference_white = f32::from(white);
    src.luminance.max = f32::from(white);
    let mut dst = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..src
    };

    dst.luminance.max = 10000.;

    Transform::new(&src, &dst, options)
}

/// Conversion preferences from the tuning and the night light temperature.
pub(super) fn options(
    tuning: &ColorTuning,
    temperature: Option<f32>,
    display: Option<Primaries>,
) -> Options {
    Options {
        vividness: f32::from(tuning.vividness) / 100.,
        temperature,
        display,
    }
}

/// Reference white after the brightness percentage; HDR content ignores it.
fn effective_white(white: Option<u16>, tuning: &ColorTuning) -> u16 {
    let nits = u32::from(white.unwrap_or(203)) * u32::from(tuning.brightness);

    (nits / 100).max(1) as u16
}

fn description(settings: &Settings) -> ColorDescription {
    let Settings {
        white,
        peak,
        min,
        tuning,
    } = settings;
    let peak = peak
        .map(|p| p as f32)
        .filter(|p| p.is_finite() && *p > 0.)
        .unwrap_or(1000.);
    let min = min.unwrap_or(0.005) as f32;

    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: stilra_color::Luminance {
            reference_white: effective_white(*white, tuning).into(),
            max: peak,
            min: if min < peak { min } else { 0. },
            ..ColorDescription::default().luminance
        },
        mastering: None,
    }
}

pub(crate) fn start_with_target(s: &mut State, settings: Settings, pixels: Pixels) {
    s.color_control.set_base(&settings);

    let description = description(&settings);
    let night = settings.tuning.night.clone();
    let profile = load_profile(&settings.tuning);
    let display = profile.as_ref().map(stilra_color::IccProfile::primaries);
    let white = description.luminance.reference_white as u16;
    let tuning = settings.tuning.clone();
    s.output_color = Some(Box::new(OutputColor {
        description,
        rows: kernel(white, options(&settings.tuning, None, display)),
        display,
        icc: profile.and_then(|profile| HdrIcc::new(profile, description.luminance.max)),
        temperature: None,
        tuning: settings.tuning,
        scratch: vec![0; s.w as usize],
        pixels,
    }));
    super::sdr_output::configure(s, &tuning);
    crate::gpu::dmabuf::restore_color_pixels(s);
    s.set_output_color(description);
    s.trace.push(Event::OutputColor(white));
    s.dirty.add(s.bounds());
    s.night_configure(night);
}

/// Config reload: the config becomes the base again and drops panel overrides.
pub(crate) fn reload(state: &mut State, settings: Settings) {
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

    if let Some(output) = &mut s.output_color
        && (output.description != description
            || output.tuning != settings.tuning
            || output.display != display
            || output.icc.as_ref().map(HdrIcc::profile) != profile.as_ref().filter(|p| p.has_lut()))
    {
        let described = output.description != description;

        output.rows = kernel(
            white,
            options(&settings.tuning, output.temperature, display),
        );
        output.display = display;
        output.icc = profile.and_then(|profile| HdrIcc::new(profile, description.luminance.max));
        output.description = description;
        output.tuning = settings.tuning;
        s.dirty.add(s.bounds());

        if described {
            s.set_output_color(description);
            s.trace.push(Event::OutputColor(white));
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
        options(&output.tuning, kelvin, output.display),
    );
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
        options(&self.tuning, self.temperature, self.display)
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

    fn span(&mut self, frame: &[u8], start: usize, len: usize) {
        let input = &mut self.scratch[..len];

        for (word, bytes) in input
            .iter_mut()
            .zip(frame[start * 4..(start + len) * 4].as_chunks::<4>().0)
        {
            *word = u32::from_le_bytes(*bytes);
        }

        self.rows
            .xrgb2101010(input, &mut self.pixels[start..start + len]);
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
