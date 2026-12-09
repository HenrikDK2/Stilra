//! Output settings and the SDR white they resolve to on an HDR output.
use stilra_color::{ColorDescription, Primaries, Transfer};
use stilra_display::{EdidIdentity, MonitorId, MonitorState, WhiteInputs, WhiteSource};
use wm_core::config::{ColorTuning, SdrGamut};

/// Output settings from the config and the display.
#[derive(Clone)]
pub(crate) struct Settings {
    /// Configured `reference-white`; `None` is `auto`.
    pub white: Option<u16>,
    /// EDID desired maximum frame-average luminance, the `auto` white source.
    pub frame_average: Option<f64>,
    pub peak: Option<f64>,
    pub min: Option<f64>,
    /// EDID red, green, blue and white chromaticity of the panel.
    pub edid_primaries: Option<stilra_display::Primaries>,
    pub tuning: ColorTuning,
    pub monitor: Monitor,
}

/// Identity and remembered state of the monitor behind the output.
#[derive(Clone, Default)]
pub(crate) struct Monitor {
    pub id: Option<MonitorId>,
    pub state: MonitorState,
    /// White estimated from the monitor's own brightness setting once the DDC reply
    /// arrived (`ddc_white` module); `None` before and when DDC is unavailable.
    pub ddc_white: Option<f64>,
    /// SDR white range of the monitor: table, DisplayID, EDID, default.
    pub range: Option<stilra_display::Range>,
    /// `ddc 40/100, table G9 60..350 -> 176 nits`, or why DDC gave nothing.
    pub ddc_note: Option<String>,
    /// `state.gamut` is what put the SDR gamut on sRGB.
    gamut_from_state: bool,
}

impl Monitor {
    /// The monitor on `connector` with EDID `caps`, and its state file.
    pub(crate) fn load(edid: Option<&EdidIdentity>, connector: &str) -> Self {
        let id = MonitorId::new(edid, connector);
        let state = crate::ctl::persist::load(&id);

        Self {
            id: Some(id),
            state,
            ..Self::default()
        }
    }

    /// The headless/nested fixture monitor on `connector`.
    pub(crate) fn fixture(connector: &str) -> Self {
        let caps = fixture_caps();
        let mut monitor = Self::load(caps.as_ref().map(EdidIdentity::of).as_ref(), connector);
        monitor.range = caps.as_ref().map(stilra_display::Range::of);

        monitor
    }

    /// The same monitor with the SDR white range its plan found.
    pub(crate) fn with_range(mut self, range: stilra_display::Range) -> Self {
        self.range = Some(range);

        self
    }

    /// The monitor after a config reload: the fixture on `fixture_output`, else the one
    /// the running `base` settings already know, with its state file read again.
    pub(crate) fn reloaded(fixture_output: Option<&str>, base: Option<&Settings>) -> Self {
        match (fixture_output, base) {
            (Some(connector), _) => Self::fixture(connector),
            (None, Some(base)) => base.monitor.refresh(),
            (None, None) => Self::default(),
        }
    }

    /// The same monitor with its state file read again.
    pub(crate) fn refresh(&self) -> Self {
        let state = self
            .id
            .as_ref()
            .map(crate::ctl::persist::load)
            .unwrap_or_default();

        Self {
            state,
            ..self.clone()
        }
    }

    /// State under config: a remembered `srgb` gamut applies unless the config chose a
    /// gamut other than the default.
    fn tune(&mut self, mut tuning: ColorTuning) -> ColorTuning {
        self.gamut_from_state =
            self.state.gamut.as_deref() == Some("srgb") && tuning.gamut == SdrGamut::default();

        if self.gamut_from_state {
            tuning.gamut = SdrGamut::Srgb;
        }

        tuning
    }
}

fn fixture_caps() -> Option<stilra_display::Capabilities> {
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(|home| std::path::PathBuf::from(home).join("stilra/fixture.edid"));
    let bytes = path.and_then(|path| std::fs::read(path).ok())?;

    stilra_display::parse(&bytes).ok()
}

/// Panel chromaticity and frame-average of `$XDG_CONFIG_HOME/stilra/fixture.edid`:
/// stands in for a display on the headless and nested backends, read by journeys.
pub(crate) fn fixture_edid() -> (Option<stilra_display::Primaries>, Option<f64>) {
    match fixture_caps() {
        Some(caps) => (
            caps.primaries.map(|field| field.value),
            caps.hdr.frame_average_nits.map(|field| field.value),
        ),
        None => (None, None),
    }
}

/// Why SDR content is not mapped onto the panel gamut.
pub(crate) type GamutFallback = &'static str;

impl Settings {
    /// Panel gamut for SDR content, or why the colorimetric sRGB path is in force.
    /// An ICC profile describes the real panel and takes precedence.
    pub(crate) fn native_gamut(&self) -> Result<[[f32; 2]; 4], GamutFallback> {
        if self.tuning.gamut == SdrGamut::Srgb {
            return Err(if self.monitor.gamut_from_state {
                "state"
            } else {
                "config"
            });
        }

        if self.tuning.icc.is_some() {
            return Err("icc profile");
        }

        let primaries = self.edid_primaries.as_ref().ok_or("no edid primaries")?;

        stilra_display::native_gamut(primaries)
    }

    /// Settings of a reloaded `config`: the fixture display and monitor on
    /// `fixture_output`, else the monitor the running `base` already knows.
    pub(crate) fn reloaded(
        config: &wm_core::config::Config,
        fixture_output: Option<&str>,
        base: Option<&Settings>,
    ) -> Self {
        let (edid_primaries, frame_average) = match fixture_output {
            Some(_) => fixture_edid(),
            None => (None, None),
        };

        Self {
            white: config.color.reference_white,
            frame_average,
            edid_primaries,
            peak: config.peak_nits,
            min: config.min_nits,
            tuning: config.color.clone(),
            monitor: Monitor::default(),
        }
        .with_monitor(Monitor::reloaded(fixture_output, base))
    }

    /// The same settings for `monitor`: its state fills what the config leaves open.
    pub(crate) fn with_monitor(mut self, mut monitor: Monitor) -> Self {
        self.tuning = monitor.tune(self.tuning);
        self.monitor = monitor;

        self
    }

    /// SDR white before the brightness percentage: config, remembered state, DDC estimate,
    /// EDID estimate, else 300 nits.
    pub(crate) fn resolved_white(&self) -> (u16, WhiteSource) {
        let (nits, source) = stilra_display::resolve_white(&self.white_inputs());

        (nits.round().clamp(1., f64::from(u16::MAX)) as u16, source)
    }

    /// Every candidate for the SDR white, strongest first.
    pub(crate) fn white_inputs(&self) -> WhiteInputs {
        WhiteInputs {
            configured: self.white.map(f64::from),
            state: self.monitor.state.white.map(f64::from),
            ddc: self.monitor.ddc_white,
            frame_average: self.frame_average,
        }
    }
}

/// Reference white after the brightness percentage; HDR content ignores it.
fn effective_white(settings: &Settings) -> u16 {
    let nits = u32::from(settings.resolved_white().0) * u32::from(settings.tuning.brightness);

    (nits / 100).max(1) as u16
}

pub(super) fn description(settings: &Settings) -> ColorDescription {
    let Settings { peak, min, .. } = settings;
    let peak = peak
        .map(|p| p as f32)
        .filter(|p| p.is_finite() && *p > 0.)
        .unwrap_or(1000.);
    let min = min.unwrap_or(0.005) as f32;

    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: stilra_color::Luminance {
            reference_white: effective_white(settings).into(),
            max: peak,
            min: if min < peak { min } else { 0. },
            ..ColorDescription::default().luminance
        },
        mastering: None,
    }
}
