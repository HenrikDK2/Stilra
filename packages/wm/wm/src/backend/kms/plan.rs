mod discover;
mod gamma;
mod hdr;
#[cfg(test)]
mod hdr_tests;
mod inputs;
mod layout;
mod matrix;
mod rotation;
mod snapshot;
pub(super) mod vrr;
pub(super) use inputs::{ReadableInput, open_new_inputs, readable_inputs};
use std::path::PathBuf;
use stilra_sys::drm::{Card, Connector, Mode};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const FORMAT: u32 = u32::from_le_bytes(*b"XR24");
#[derive(Default)]
pub struct Options {
    pub card: Option<PathBuf>,
    pub output: Option<String>,
    pub mode: Option<String>,
    pub vrr: Option<String>,
    vrr_policy: Option<vrr::Policy>,
    vrr_default: wm_core::config::Vrr,
    pub hdr: bool,
    /// `--hdr on|off` as given; `None` leaves KMS to config and the EDID.
    pub hdr_flag: Option<bool>,
    /// `stilra hdr on|off`: wins over config and `--hdr`; never written to disk.
    pub runtime_hdr: Option<bool>,
    pub dry: bool,
    /// Running backend name (set by `configure`).
    pub backend: String,
    pub snapshot: Option<PathBuf>,
    pub fake: Option<super::scanout::FakeDevice>,
    pub scanout: bool,
    /// Color tuning of the config, for the planned gamma table.
    pub tuning: wm_core::config::ColorTuning,
    named: Vec<wm_core::config::NamedOutput>,
    scale_120: u32,
    pub overrides: stilra_display::Overrides,
}

impl Options {
    pub fn start_color(
        &self,
        s: &mut crate::state::State,
        plan: Option<&Plan>,
        backend: &str,
        outputs: usize,
    ) {
        use crate::render::output_color::{self, Settings};

        let white = self.tuning.reference_white;
        let tuning = self.tuning.clone();

        if backend == "headless" {
            self.start_named_color(s);
            return;
        }

        if let Some(h) = plan.and_then(|p| p.color.hdr.as_ref()) {
            let damage = Box::new(crate::render::Damage::new(s.w, s.h));
            let settings = Settings {
                white,
                frame_average: h.frame_average,
                edid_primaries: h.primaries,
                peak: h.peak,
                min: h.min,
                tuning,
            };

            output_color::start_with_target(s, settings, super::Pixels::Pending(damage));
        } else if backend == "nested"
            && outputs == 1
            && s.gpu.is_some()
            && self
                .named
                .iter()
                .find(|output| output.name == s.outputs[0].name)
                .and_then(|output| output.hdr)
                .unwrap_or(self.hdr)
        {
            let fixture = output_color::fixture_edid();
            let settings = Settings {
                white,
                frame_average: fixture.1,
                edid_primaries: fixture.0,
                peak: self.overrides.peak_nits,
                min: self.overrides.min_nits,
                tuning,
            };

            output_color::start_with_target(
                s,
                settings,
                super::Pixels::Memory(vec![0; s.frame_bytes() / 4].into()),
            );
        } else {
            let settings = Settings {
                white,
                frame_average: None,
                edid_primaries: None,
                peak: None,
                min: None,
                tuning,
            };

            output_color::start_sdr(s, settings);
        }
    }

    pub(crate) fn start_named_color(&self, state: &mut crate::state::State) {
        use crate::render::output_color::{self, Settings};

        let fixture = output_color::fixture_edid();
        let settings = Settings {
            white: self.tuning.reference_white,
            frame_average: fixture.1,
            edid_primaries: fixture.0,
            peak: self.overrides.peak_nits,
            min: self.overrides.min_nits,
            tuning: self.tuning.clone(),
        };

        state.per_output_hdr = Some(self.hdr);
        state.set_named_hdr(&self.named, &settings);

        if state.output_color.is_none() {
            output_color::start_sdr(state, settings);
        }
    }

    /// HDR request for connector `name`: its `output NAME { hdr }`, then `--hdr`,
    /// else automatic for displays whose EDID reports PQ.
    pub fn hdr_request(&self, name: &str) -> hdr::Request {
        self.runtime_hdr
            .or_else(|| {
                self.named
                    .iter()
                    .find(|output| output.name == name)
                    .and_then(|output| output.hdr)
            })
            .or(self.hdr_flag)
            .map_or(hdr::Request::Auto, hdr::Request::from)
    }

    /// Config reload: takes the settings that decide HDR signalling. A runtime
    /// `stilra hdr on|off` holds until the config changes an output's `hdr`.
    pub fn reload_hdr(&mut self, config: &wm_core::config::Config) {
        let requested = |named: &[wm_core::config::NamedOutput]| {
            named
                .iter()
                .map(|output| (output.name.clone(), output.hdr))
                .collect::<std::collections::BTreeMap<_, _>>()
        };

        if requested(&self.named) != requested(&config.named_outputs) {
            self.runtime_hdr = None;
        }

        self.named.clone_from(&config.named_outputs);
        self.tuning = config.color.clone();
        self.hdr_overrides(config);
    }

    fn hdr_overrides(&mut self, config: &wm_core::config::Config) {
        self.overrides.peak_nits = config.peak_nits;
        self.overrides.min_nits = config.min_nits;
        self.overrides.reference_white_nits = config.color.reference_white.map(f64::from);
        self.overrides.unknown_light_levels =
            config.color.metadata == wm_core::config::HdrMetadata::None;
    }

    pub fn configure(&mut self, backend: &str, config: &wm_core::config::Config) -> Result<()> {
        self.named.clone_from(&config.named_outputs);
        self.backend = backend.to_owned();
        self.scale_120 = config.scale_120.unwrap_or(120);
        self.tuning = config.color.clone();
        self.vrr_policy = self.vrr.as_deref().map(vrr::Policy::cli).transpose()?;
        self.vrr_default = config.vrr;
        self.hdr_overrides(config);

        if self.snapshot.is_some() && !self.dry {
            return Err("--kms-snapshot requires --dry-run".into());
        }

        if self.dry && backend != "kms" {
            return Err("--dry-run requires --backend kms".into());
        }

        Ok(())
    }
}

pub struct Plan {
    pub card: Card,
    pub crtc: u32,
    pub pipe: u32,
    pub connector: u32,
    /// DRM connector name, e.g. `DP-1`.
    pub name: String,
    pub color: hdr::ConnectorPlan,
    pub previous_metadata: Option<Vec<u8>>,
    pub plane: u32,
    pub cursor: Option<u32>,
    pub mode: Mode,
    pub(super) vrr: vrr::Plan,
    pub props: Vec<(u32, String, u32, u64)>,
}

fn hz(m: &Mode) -> f64 {
    f64::from(m.clock) * 1000.0 / f64::from(m.htotal) / f64::from(m.vtotal)
        * if m.flags & 16 != 0 { 2.0 } else { 1.0 }
        / if m.flags & 32 != 0 { 2.0 } else { 1.0 }
        / f64::from(m.vscan.max(1))
}

fn select(
    modes: &[Mode],
    caps: Option<&stilra_display::Capabilities>,
    spec: Option<&str>,
) -> Result<Mode> {
    if let Some(spec) = spec {
        let (size, h) = spec.split_once('@').ok_or("expected WxH@Hz")?;
        let (w, y) = size.split_once('x').ok_or("expected WxH@Hz")?;
        let (w, y, h) = (w.parse::<u16>()?, y.parse::<u16>()?, h.parse::<f64>()?);
        return modes
            .iter()
            .filter(|m| m.hdisplay == w && m.vdisplay == y && (hz(m) - h).abs() < 0.51)
            .min_by(|a, b| (hz(a) - h).abs().total_cmp(&(hz(b) - h).abs()))
            .copied()
            .ok_or_else(|| "requested mode unavailable".into());
    }

    let preferred = caps
        .into_iter()
        .flat_map(|c| &c.modes)
        .filter(|m| m.preferred_by.contains(&stilra_display::Source::DisplayId))
        .find_map(|m| {
            modes.iter().find(|k| {
                u32::from(k.hdisplay) == m.timing.width
                    && u32::from(k.vdisplay) == m.timing.height
                    && (hz(k) - m.timing.refresh_hz()).abs() < 0.1
            })
        });
    preferred
        .or_else(|| modes.iter().find(|m| m.mode_type & 8 != 0))
        .or(modes.first())
        .copied()
        .ok_or_else(|| "no modes".into())
}

impl Plan {
    pub fn dry_run(opts: &Options, renderer: crate::gpu::Selection) -> Result<()> {
        let Some(dir) = &opts.snapshot else {
            let plan = Self::discover(opts, |path| Card::open(path, false))?
                .ok_or("no matching connected output")?;
            let size = (plan.mode.hdisplay.into(), plan.mode.vdisplay.into());
            let gpu = renderer.open("kms", size)?;
            println!(
                "renderer={}",
                if gpu.is_some() { "vulkan" } else { "software" }
            );
            return readable_inputs(true);
        };

        let connectors = dir.join("connectors");

        if connectors.try_exists()? {
            return layout::print(&connectors, opts);
        }

        snapshot::print(dir, opts)
    }

    /// This plan re-reads a connector we already changed: the connector as it was
    /// before the first change, held by `old`, is what restoring must write.
    pub fn inherit_restore(&mut self, old: &Self) {
        self.color.inherit_previous(&old.color);
        self.previous_metadata.clone_from(&old.previous_metadata);
    }

    /// The driver refused the HDR modeset; the connector is committed as SDR.
    pub fn fall_back_to_sdr(&mut self, reason: String) {
        self.color.fall_back(reason);

        for setting in &self.color.settings {
            for (_, key, _, value) in &mut self.props {
                if key == setting.key {
                    *value = setting.value;
                }
            }
        }
    }

    pub fn restore_color(&self) -> std::io::Result<()> {
        if self.color.hdr.is_none() && self.color.settings.iter().all(|p| p.previous == p.value) {
            return Ok(());
        }

        let mut request = self.card.atomic_request();
        // Recreate saved bytes: the old blob ID can expire after the first commit.
        let blob = self
            .previous_metadata
            .as_deref()
            .map(|b| self.card.create_blob(b))
            .transpose()?;
        let result = (|| {
            for p in &self.color.settings {
                let value = if p.key == stilra_sys::drm::HDR_OUTPUT_METADATA {
                    blob.unwrap_or(0).into()
                } else {
                    p.previous
                };
                request.set(self.connector, &self.card.scalar_property(p.id)?, value)?;
            }

            request.commit(stilra_sys::drm::ALLOW_MODESET, 0)
        })();

        if let Some(id) = blob {
            self.card.destroy_blob(id)?;
        }

        result
    }

    pub fn refresh_mhz(&self) -> i32 {
        (hz(&self.mode) * 1000.).round() as i32
    }
}

fn connector_name(c: &Connector) -> String {
    let types = [
        "Unknown",
        "VGA",
        "DVI-I",
        "DVI-D",
        "DVI-A",
        "Composite",
        "SVIDEO",
        "LVDS",
        "Component",
        "DIN",
        "DP",
        "HDMI-A",
        "HDMI-B",
        "TV",
        "eDP",
        "Virtual",
        "DSI",
        "DPI",
        "Writeback",
        "SPI",
        "USB",
    ];
    format!(
        "{}-{}",
        types.get(c.kind as usize).unwrap_or(&"Unknown"),
        c.index
    )
}

fn print_dpms(active: Option<&stilra_sys::drm::Property>) {
    if let Some(active) = active {
        println!(
            "DPMS dry-run: ACTIVE id={} off=0 on=1 restore={}",
            active.id, active.value
        );
    }
}
